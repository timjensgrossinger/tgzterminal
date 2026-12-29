//! Vendor-neutral "agent herd" model: every AI agent this terminal can see,
//! together with its subagents, its status, and the pane that owns it.
//!
//! Two very different producers feed this model, which is why it deliberately
//! contains no GUI, mux or terminal types:
//!
//! - Filesystem sources (see [`claude`]) run on the overlay thread. They can
//!   see agents this terminal does not own, and they can see subagents, which
//!   run inside their parent process and are therefore invisible to any
//!   process-based detection.
//! - Pane sources run on the GUI thread, because they need the mux. They are
//!   the floor: every vendor gets a row from pane detection even when no
//!   filesystem source knows about it.
//!
//! [`join_sessions_with_panes`] stitches the two together. Everything else
//! here is pure and unit tested.

#![allow(dead_code)]

pub mod antigravity;
pub mod background;
pub mod claude;
pub mod codex;
pub mod copilot;
pub mod file_history;
pub mod gemini;
pub mod incremental;
pub mod opencode;
pub mod quota;
pub mod sessions;
pub mod touched;
pub mod transcript;
pub mod usage;
pub mod usage_history;
pub mod vendor;
pub mod wsl_proc;

use std::collections::HashMap;

use crate::agent_herd::vendor::{AgentVendor, VendorSession};
use mux::pane::PaneId;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// How long after its last write a subagent transcript still counts as active.
const SUBAGENT_ACTIVITY_WINDOW: Duration = Duration::from_secs(10);

/// How long a background subagent whose result the parent has not been handed
/// yet (see `background`) may stay silent and still count as working.
///
/// A pending agent is working by its parent's own account, however long a
/// single tool call keeps its transcript quiet; the cap only guards against a
/// notification that never arrives, which would otherwise spin the row for
/// the rest of the session.
const SUBAGENT_PENDING_MAX_QUIET: Duration = Duration::from_secs(30 * 60);

/// How long a nominally-`Working` agent may go without activity before the view
/// stops believing it.
///
/// The last line of defence, not the mechanism: a vendor that reports a real
/// turn boundary is caught by [`TurnState`] in seconds. This only covers the
/// vendors that report nothing at all.
const WORKING_STALE_AFTER: Duration = Duration::from_secs(300);

/// How recent the newest transcript event must be for the activity headline to
/// claim the agent is doing it *now* rather than that it did it last.
///
/// Wider than [`SUBAGENT_ACTIVITY_WINDOW`] because a single tool call routinely
/// runs longer than that — a build, a test run, a long web fetch — and the
/// transcript stays silent for its whole duration.
const ACTIVITY_FRESH_WINDOW: Duration = Duration::from_secs(120);

/// sRGB color for "this agent is waiting on you".
///
/// The amber the sidebar has always used for waiting badges. It is now the
/// *default* rather than the only answer: `SidebarPalette::attention` carries
/// the themed colour and every herd paint site reads that, so a branded theme
/// (`sidebar_theme = "Brand"`, coloured by `BRAND_ATTENTION`) speaks its own
/// attention colour. This constant is what the unbranded palettes seed that
/// field with.
///
/// Still hardcoded, deliberately: `subagent_status_color`'s Blocked shade in
/// `sidebar.rs`, which colours the subagent tree rather than the waiting queue.
pub const ATTENTION_RGB: (u8, u8, u8) = (240, 184, 66);

/// Coarse agent state, shared across vendors.
///
/// Variant order is display and sort order: the thing that needs you comes
/// first, the thing you can ignore comes last. `derive(Ord)` makes that the
/// sort key directly, so don't reorder without checking [`sort_agents`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HerdStatus {
    /// Waiting on the human: permission prompt, elicitation, sandbox request.
    Blocked,
    /// Actively working.
    Working,
    /// Alive and waiting for a prompt.
    Idle,
    /// Finished while you weren't looking, and you haven't looked yet.
    /// Derived by the view, never reported by a source.
    Done,
    Unknown,
}

/// User-facing status derived from source status plus transcript freshness.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HerdDisplayStatus {
    NeedsApproval,
    Working,
    WaitingForInput,
    Idle,
    Done,
    Unknown,
}

impl HerdDisplayStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::NeedsApproval => "needs approval",
            Self::Working => "working",
            Self::WaitingForInput => "waiting for input",
            Self::Idle => "idle",
            Self::Done => "done",
            Self::Unknown => "unknown",
        }
    }

    pub fn is_attention(self) -> bool {
        matches!(self, Self::NeedsApproval)
    }
}

impl HerdStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Blocked => "blocked",
            Self::Working => "working",
            Self::Idle => "idle",
            Self::Done => "done",
            Self::Unknown => "unknown",
        }
    }

    /// Status dot. `Done` shares `Working`'s glyph and is distinguished by
    /// being drawn dim, mirroring how the sidebar dims exited panes.
    pub fn glyph(self) -> &'static str {
        match self {
            Self::Blocked => "◐",
            Self::Working | Self::Done => "●",
            Self::Idle => "○",
            Self::Unknown => "·",
        }
    }

    /// True when the agent is doing something that Ctrl-C would meaningfully
    /// interrupt. Mirrors the toolbelt's Stop gate.
    pub fn is_interruptible(self) -> bool {
        matches!(self, Self::Working | Self::Blocked)
    }
}

/// Map Claude Code's `~/.claude/sessions/<pid>.json` `status` field.
///
/// The vocabulary is an undocumented internal, so an unrecognised value must
/// never be treated as "fine": a `waitingFor` reason alongside an unknown
/// status still means the agent is blocked on the human, which is the one
/// state we cannot afford to miss.
pub fn status_from_claude(status: &str, waiting_for: Option<&str>) -> HerdStatus {
    match status.trim().to_ascii_lowercase().as_str() {
        "waiting" => HerdStatus::Blocked,
        "busy" | "running" | "thinking" | "compacting" => HerdStatus::Working,
        "idle" => HerdStatus::Idle,
        "done" => HerdStatus::Done,
        _ if waiting_for.is_some() => HerdStatus::Blocked,
        _ => HerdStatus::Unknown,
    }
}

/// Infer a subagent's status from the tail of its transcript.
///
/// `last_type` / `stop_reason` come from the last complete JSONL line;
/// `mtime` is the transcript's last write. The parent's `Task` tool result is
/// deliberately not consulted — it is pinned at `"async_launched"` for the
/// life of the session and never updated on completion.
pub fn subagent_status(
    last_type: Option<&str>,
    stop_reason: Option<&str>,
    mtime: Option<SystemTime>,
    now: SystemTime,
) -> HerdStatus {
    if last_type == Some("assistant") && stop_reason == Some("end_turn") {
        return HerdStatus::Done;
    }
    let recently_written = mtime
        .and_then(|mtime| now.duration_since(mtime).ok())
        .map(|age| age < SUBAGENT_ACTIVITY_WINDOW)
        .unwrap_or(false);
    if recently_written {
        return HerdStatus::Working;
    }
    // Quiet, but never signed off: the transcript was truncated, the agent
    // died, or it is between turns. Claiming either "working" or "done" here
    // would be a guess, so say so.
    HerdStatus::Unknown
}

/// What a transcript's own turn structure says, independent of file mtime.
///
/// Every vendor writes to its transcript while it works, so freshness alone
/// cannot tell "working" from "just finished" -- worse, Claude Code appends
/// bookkeeping records (`ai-title`, `mode`, `atis-latch`) while a session sits
/// idle at its prompt, so a fresh mtime is routinely a lie. What is not a lie
/// is the turn boundary the agent writes when it stops: `stop_reason:
/// "end_turn"` for Claude, a `task_complete` event for Codex. Those are
/// monotone and timestamped, so they can overrule a status the agent reports
/// about itself and a status guessed from the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum TurnState {
    /// The last thing in the transcript is mid-turn: a tool call, or a result
    /// being fed back.
    Working,
    /// The agent signed off. It is waiting for a human, not working.
    Finished,
    /// A call the agent cannot answer itself is outstanding: it asked the human
    /// a question, or asked to be let out of plan mode. Stronger than
    /// `Finished` -- the turn is not over, it is *held*, and a human is the
    /// bottleneck -- so it resolves to [`HerdStatus::Blocked`] rather than
    /// `Idle`. See `promote_awaiting_human`.
    AwaitingHuman,
    /// No turn boundary this vendor exposes, or nothing readable.
    #[default]
    Unknown,
}

/// A subagent: a `Task` agent running inside its parent's process.
#[derive(Clone, Debug, PartialEq)]
pub struct HerdSubagent {
    pub agent_id: String,
    /// Subagent type, e.g. `"Explore"`.
    pub agent_type: String,
    pub description: String,
    pub status: HerdStatus,
    /// Nesting depth; 1 for a subagent spawned by the top-level session.
    pub depth: u32,
    pub last_activity: Option<SystemTime>,
    /// A background agent the parent launched and has not been handed the
    /// result of yet (see `background::pending_agents`).
    pub pending: bool,
}

/// Colors resolved on the GUI thread and handed to the renderer,
/// so the renderer thread never reads config or the palette.
#[derive(Clone, Debug)]
pub struct HerdTheme {
    /// Adapter id → dot colour.
    pub adapter_colors: HashMap<String, (u8, u8, u8)>,
    /// sRGB colour for agents waiting on the human.
    pub attention: (u8, u8, u8),
    pub dim: (u8, u8, u8),
    pub accent: (u8, u8, u8),
}

/// What kind of thing an agent did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HerdEventKind {
    /// A tool call: `Edit sidebar.rs`, `Bash cargo check`.
    Tool,
    /// Prose the agent wrote.
    Assistant,
    /// Anything the source told us about that is neither of the above.
    Notice,
    /// Claude thinking block.
    Thinking,
    /// A tool result/output.
    ToolResult,
    /// Agent spawned a subagent.
    SubagentSpawn,
}

impl HerdEventKind {
    /// Short tag shown in the agent log overlay.
    pub fn label(self) -> &'static str {
        match self {
            HerdEventKind::Tool => "tool",
            HerdEventKind::Assistant => "msg",
            HerdEventKind::Notice => "note",
            HerdEventKind::Thinking => "think",
            HerdEventKind::ToolResult => "result",
            HerdEventKind::SubagentSpawn => "spawn",
        }
    }
}

/// Rich content payload for a herd event.
#[derive(Clone, Debug, PartialEq)]
pub enum HerdContent {
    /// Single-line summary text.
    SingleLine(String),
    /// Multi-line text (prose, logs).
    MultiLine(String),
    /// A fenced code block with optional language tag.
    CodeBlock { lang: String, code: String },
    /// Structured tool arguments as JSON.
    ToolArgs {
        name: String,
        args: serde_json::Value,
    },
    /// Tool execution output, possibly truncated.
    ToolResult { output: String, truncated: bool },
}

impl HerdContent {
    /// True for variants that span more than one visual line.
    pub fn is_multiline(&self) -> bool {
        matches!(
            self,
            Self::MultiLine(_) | Self::CodeBlock { .. } | Self::ToolResult { .. }
        )
    }
}

/// One thing an agent did, as read from its own transcript.
#[derive(Clone, Debug, PartialEq)]
pub struct HerdEvent {
    /// When it happened, when the source timestamps it.
    pub at: Option<SystemTime>,
    pub kind: HerdEventKind,
    /// Rich content payload.
    pub content: HerdContent,
    /// Correlates a Tool call with its ToolResult.
    pub tool_use_id: Option<String>,
    /// Links a subagent event back to its parent agent.
    pub parent_id: Option<String>,
}

impl HerdEvent {
    /// Backward-compatible single-line display text.
    pub fn display_text(&self) -> String {
        match &self.content {
            HerdContent::SingleLine(s) => s.clone(),
            HerdContent::MultiLine(s) => s.lines().next().unwrap_or("").to_string(),
            HerdContent::CodeBlock { lang, code } => {
                if lang.is_empty() {
                    format!("```{}", code.lines().next().unwrap_or(""))
                } else {
                    format!("```{lang} {}", code.lines().next().unwrap_or(""))
                }
            }
            HerdContent::ToolArgs { name, args } => {
                let s = args.to_string();
                let summary = if s.chars().count() > 80 {
                    format!("{}…", s.chars().take(77).collect::<String>())
                } else {
                    s
                };
                format!("{name} {summary}")
            }
            HerdContent::ToolResult { output, truncated } => {
                let first = output.lines().next().unwrap_or("");
                if *truncated {
                    format!("{first}…")
                } else {
                    first.to_string()
                }
            }
        }
    }
}

/// Recursive subagent tree node.
#[derive(Clone, Debug, PartialEq)]
pub struct SubagentNode {
    pub agent_id: String,
    pub agent_type: String,
    pub description: String,
    pub status: HerdStatus,
    pub depth: u32,
    /// The subagent transcript's last write, when known.
    pub last_activity: Option<SystemTime>,
    pub children: Vec<SubagentNode>,
    pub events: Vec<HerdEvent>,
}

/// Drop subagents that finished more than `keep` ago from a tree, along with
/// everything under them. A long-lived session otherwise lists every helper it
/// ever started. A node that is not finished, or whose last write is unknown,
/// is kept: hiding live work would be worse than a long list.
pub fn prune_finished_subagents(tree: &mut Vec<SubagentNode>, keep: Duration, now: SystemTime) {
    tree.retain(|node| {
        let finished = matches!(
            node.status,
            HerdStatus::Done | HerdStatus::Unknown | HerdStatus::Idle
        );
        let old = node
            .last_activity
            .and_then(|at| now.duration_since(at).ok())
            .is_some_and(|age| age > keep);
        !(finished && old)
    });
    for node in tree.iter_mut() {
        prune_finished_subagents(&mut node.children, keep, now);
    }
}

impl SubagentNode {
    /// Find a node by agent_id, searching recursively.
    pub fn find_mut(&mut self, agent_id: &str) -> Option<&mut SubagentNode> {
        if self.agent_id == agent_id {
            return Some(self);
        }
        for child in &mut self.children {
            if let Some(found) = child.find_mut(agent_id) {
                return Some(found);
            }
        }
        None
    }
}

/// What an agent is doing, and what it did just before that.
///
/// `current` is deliberately separate from `recent.last()`: the headline needs
/// the newest *tool* call, which is what "doing" means, while the log keeps
/// prose too so the drill-down reads as a narrative.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HerdActivity {
    pub current: Option<HerdEvent>,
    /// Oldest first, so the log renders top-down and appends at the bottom.
    pub recent: Vec<HerdEvent>,
    /// Recursive subagent tree, parallel to the flat `subagents` list.
    pub subagent_tree: Vec<SubagentNode>,
}

impl HerdActivity {
    pub fn is_empty(&self) -> bool {
        self.current.is_none() && self.recent.is_empty()
    }

    /// Newest activity timestamp we know of.
    pub fn last_activity(&self) -> Option<SystemTime> {
        self.current
            .as_ref()
            .and_then(|event| event.at)
            .into_iter()
            .chain(self.recent.iter().filter_map(|event| event.at))
            .max()
    }

    /// Headline for the agent row.
    ///
    /// `now:` is only claimed when the agent is actually working *and* the
    /// newest event is recent enough to still be in flight; otherwise the
    /// honest label is `last:`. Guessing "now" from a stale transcript is how a
    /// finished agent ends up looking busy.
    pub fn headline(&self, status: HerdStatus, now: SystemTime) -> Option<(&'static str, String)> {
        let event = self.current.as_ref().or_else(|| self.recent.last())?;
        let fresh = event
            .at
            .and_then(|at| now.duration_since(at).ok())
            .map(|age| age <= ACTIVITY_FRESH_WINDOW)
            .unwrap_or(false);
        let label = if status == HerdStatus::Working && fresh {
            "now"
        } else {
            "last"
        };
        Some((label, event.display_text()))
    }
}

/// One agent in the herd.
#[derive(Clone, Debug, PartialEq)]
pub struct HerdAgent {
    /// Human-facing name: the session's own name, else the pane title.
    pub name: String,
    /// Adapter id: `"claude"`, `"codex"`, … Empty when wholly unidentified.
    pub provider: String,
    /// The vendor this agent belongs to.
    pub vendor: AgentVendor,
    pub status: HerdStatus,
    /// Why it is blocked, when the source tells us.
    /// The turn ended on a temporary API error with this record id; see
    /// [`vendor::VendorSession::retry_error`].
    pub retry_error: Option<String>,
    pub blocked_reason: Option<String>,
    pub model: Option<String>,
    pub cwd: Option<PathBuf>,
    /// Repo root, used as the grouping key.
    pub project_root: Option<PathBuf>,
    pub git_branch: Option<String>,
    pub pid: Option<u32>,
    /// The pane that owns this agent. `None` means we could not bind it to a
    /// pane, so it cannot be stopped or focused from here.
    pub pane_id: Option<PaneId>,
    pub session_id: Option<String>,
    pub started_at: Option<SystemTime>,
    pub status_changed_at: Option<SystemTime>,
    pub subagents: Vec<HerdSubagent>,
    /// What this agent is doing, when a source could read its transcript.
    pub activity: Option<HerdActivity>,
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    /// How full the model's context window is, in percent, when known.
    pub context_percent: Option<u8>,
    /// When the session last made a model request; drives the cold-cache
    /// marker. Only filesystem sources know it.
    pub last_turn_at: Option<SystemTime>,
    pub cost: Option<String>,
    /// Whether row actions resolved successfully for its bound pane.
    pub can_attach: bool,
    pub can_open_logs: bool,
    /// Where the session's files were found; `Host` for a pane-only row.
    pub origin: vendor::SessionOrigin,
    /// The home the session was found under (see [`vendor::VendorSession::home`]);
    /// `None` for a pane-only row, meaning this machine's home.
    pub home: Option<PathBuf>,
    /// `status` came from the program's own live report (OSC 7501), so a
    /// quiet transcript does not make it stale.
    pub status_reported: bool,
}

impl HerdAgent {
    /// Grouping label: repo directory name, else cwd name, else a placeholder.
    pub fn project_label(&self) -> String {
        self.project_root
            .as_deref()
            .or(self.cwd.as_deref())
            .and_then(|path| path.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "—".to_string())
    }

    /// Stop is only offered when we know which pane to send Ctrl-C to and
    /// there is something to interrupt.
    pub fn can_stop(&self) -> bool {
        self.pane_id.is_some() && self.status.is_interruptible()
    }

    /// Source status is authoritative while active; stale transcript activity
    /// turns a nominally working row into a useful waiting/idle hint.
    pub fn display_status(&self, now: SystemTime) -> HerdDisplayStatus {
        if self.blocked_reason.is_some() || self.status == HerdStatus::Blocked {
            return HerdDisplayStatus::NeedsApproval;
        }
        match self.status {
            HerdStatus::Blocked => HerdDisplayStatus::NeedsApproval,
            HerdStatus::Working => {
                // A parent whose own transcript has gone quiet is not stale
                // while a subagent it spawned is still working, nor while the
                // program itself says it is working.
                let stale = !self.status_reported
                    && !self
                        .subagents
                        .iter()
                        .any(|sub| subagent_is_working(sub, now))
                    && self
                        .activity
                        .as_ref()
                        .and_then(HerdActivity::last_activity)
                        .and_then(|at| now.duration_since(at).ok())
                        .is_some_and(|age| age >= WORKING_STALE_AFTER);
                if stale {
                    HerdDisplayStatus::WaitingForInput
                } else {
                    HerdDisplayStatus::Working
                }
            }
            HerdStatus::Idle => HerdDisplayStatus::WaitingForInput,
            HerdStatus::Done => HerdDisplayStatus::Done,
            // A recent write means the agent was active, not that it is
            // working now: a finished turn writes the transcript on its way
            // out, and Claude's own session file carries no `status` field to
            // correct it with, so promoting freshness to `Working` left every
            // idle agent reading as busy until the transcript aged out. The
            // live pane is the only thing that can say, and it already wins in
            // `join_sessions_with_panes`; with no pane, `Unknown` is the honest
            // answer.
            HerdStatus::Unknown => HerdDisplayStatus::Unknown,
        }
    }

    /// Identity that survives the list being rebuilt and re-sorted.
    pub fn key(&self) -> AgentKey {
        match (&self.session_id, self.pane_id, self.pid) {
            (Some(session_id), _, _) if !session_id.is_empty() => {
                AgentKey::Session(session_id.clone())
            }
            (_, Some(pane_id), _) => AgentKey::Pane(pane_id),
            (_, _, Some(pid)) => AgentKey::Pid(pid),
            _ => AgentKey::Name(self.name.clone()),
        }
    }

    /// Can this row be brought on screen? A session with no bound pane is
    /// "detached": it exists, but there is nothing here to focus.
    pub fn is_detached(&self) -> bool {
        self.pane_id.is_none()
    }

    /// Status dot colour for this agent's vendor.
    pub fn vendor_dot_color(&self) -> (u8, u8, u8) {
        self.vendor.dot_color()
    }

    /// Unicode glyph for this agent's vendor.
    pub fn vendor_glyph(&self) -> &'static str {
        self.vendor.glyph()
    }
}

/// A Claude session as read from `~/.claude/sessions/<pid>.json`, before it is
/// joined to a pane.
#[derive(Clone, Debug, PartialEq)]
pub struct ClaudeSession {
    pub pid: u32,
    /// Claude's `procStart`: the process's start time in its own pid
    /// namespace, which tells a live session from a reused pid.
    pub proc_start: Option<u64>,
    /// See [`crate::agent_herd::vendor::VendorSession::interactive`].
    pub interactive: bool,
    pub session_id: String,
    pub cwd: PathBuf,
    pub project_root: Option<PathBuf>,
    pub name: Option<String>,
    /// Whether `name` is Claude's own `nameSource: "derived"` — a slug of the
    /// working directory plus a short hash, e.g. `tgzterminal-72`. It says
    /// nothing the project column does not already say, so the transcript's
    /// `ai-title` is preferred over it.
    pub name_is_derived: bool,
    pub status: HerdStatus,
    pub blocked_reason: Option<String>,
    pub started_at: Option<SystemTime>,
    pub status_changed_at: Option<SystemTime>,
    pub subagents: Vec<HerdSubagent>,
}

/// Stable identity of a herd row, used instead of its position in the list.
///
/// The list is rebuilt on every paint and `sort_agents` reorders it by status,
/// so an index captured at paint time can address a different agent by the time
/// the click arrives — expanding one row and focusing another.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum AgentKey {
    /// The vendor's own session id: survives the agent moving between panes.
    Session(String),
    /// A pane-only agent (detected live, no session file).
    Pane(PaneId),
    /// A session file with no id recorded.
    Pid(u32),
    /// Nothing identifying at all; the display name is the last resort.
    Name(String),
}

/// An agent pane as detected on the GUI thread.
#[derive(Clone, Debug, PartialEq)]
pub struct PaneAgentRow {
    pub pane_id: PaneId,
    /// Adapter id from pane detection, when it identified one.
    pub provider: Option<String>,
    pub title: String,
    pub status: HerdStatus,
    pub model: Option<String>,
    pub session_id: Option<String>,
    pub cwd: Option<PathBuf>,
    pub project_root: Option<PathBuf>,
    pub git_branch: Option<String>,
    /// Every pid in this pane's foreground process tree, used to bind a
    /// filesystem-discovered session to this pane.
    pub pids: HashSet<u32>,
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    /// How full the model's context window is, in percent, when known.
    pub context_percent: Option<u8>,
    pub cost: Option<String>,
    pub activity: Option<HerdActivity>,
    pub can_attach: bool,
    pub can_open_logs: bool,
    /// `status` is the program's own live report (OSC 7501 program status),
    /// not a reading of the screen. It already accounts for the program's
    /// subagents and for its turn ending, so the transcript heuristics in
    /// `join_sessions_with_panes` must not second-guess it.
    pub program_reported: bool,
}

/// Promote a resolved status to `Working` when a subagent is working.
///
/// Only `Idle` and `Unknown` are escalated: `Blocked` outranks working (the
/// human is the bottleneck), `Working` is already right, and `Done` is a view
/// state the sources never report.
fn escalate_for_subagents(
    status: HerdStatus,
    subagents: &[HerdSubagent],
    now: SystemTime,
) -> HerdStatus {
    if !matches!(status, HerdStatus::Idle | HerdStatus::Unknown) {
        return status;
    }
    if subagents.iter().any(|sub| subagent_is_working(sub, now)) {
        return HerdStatus::Working;
    }
    status
}

/// Demote a nominally-working agent whose transcript says the turn is over.
///
/// Only `Working` is touched: `Blocked` means a human is the bottleneck, and
/// `Idle`/`Done`/`Unknown` are already at least as quiet as `Finished` is.
fn veto_finished_turn(
    status: HerdStatus,
    turn: TurnState,
    subagents: &[HerdSubagent],
    now: SystemTime,
) -> HerdStatus {
    if turn != TurnState::Finished || status != HerdStatus::Working {
        return status;
    }
    // The parent signs off its own turn while a subagent it spawned is still
    // running, so a live subagent has to survive the veto or the row goes quiet
    // in the middle of the work it is reporting.
    if subagents.iter().any(|sub| subagent_is_working(sub, now)) {
        return HerdStatus::Working;
    }
    HerdStatus::Idle
}

/// Promote a row to `Blocked` when the transcript shows a human-gated call
/// outstanding.
///
/// `Blocked` is the top of `HerdStatus`, so `Working`, `Idle` and `Unknown` all
/// yield to it. `Done` is left alone: a row the view has already retired should
/// not come back to life, and an already-`Blocked` row has nothing to gain.
///
/// Unlike `veto_finished_turn` there is no subagent exemption. A parent that is
/// holding a question in front of the human is blocked whatever its subagents
/// are doing -- nothing progresses until the human answers.
fn promote_awaiting_human(status: HerdStatus, turn: TurnState) -> HerdStatus {
    if turn != TurnState::AwaitingHuman {
        return status;
    }
    match status {
        HerdStatus::Working | HerdStatus::Idle | HerdStatus::Unknown => HerdStatus::Blocked,
        HerdStatus::Blocked | HerdStatus::Done => status,
    }
}

/// Whether a subagent is working *now*, rather than when the scan ran.
///
/// `subagent_status` evaluates [`SUBAGENT_ACTIVITY_WINDOW`] against the clock at
/// scan time and the result is then cached, so a scan that is slow, or one that
/// stopped happening at all, kept promoting its parent to `Working` long after
/// the subagent had gone quiet. Re-checking the timestamp at the point of use
/// makes the window mean what it says.
///
/// A pending background agent is the exception to the window: its parent has
/// not been told it finished, so it counts as working through a silence as
/// long as [`SUBAGENT_PENDING_MAX_QUIET`] -- one long tool call routinely
/// keeps its transcript quiet far longer than ten seconds, and the parent row
/// used to go still in the middle of exactly that work. A subagent that signed
/// off (`Done`) is never working, pending or not.
pub fn subagent_is_working(sub: &HerdSubagent, now: SystemTime) -> bool {
    // A time slightly in the future (clock skew between this machine and a
    // WSL or network filesystem) counts as just written.
    let quiet_for =
        |at: SystemTime, window: Duration| now.duration_since(at).map_or(true, |age| age < window);
    if sub.status == HerdStatus::Done {
        return false;
    }
    if sub.pending {
        // "Pending" rests on the parent's account alone, so it needs a
        // transcript time to bound it. Without one it used to count as fresh,
        // and a launch whose result never came spun the row for the rest of
        // the session.
        return sub
            .last_activity
            .is_some_and(|at| quiet_for(at, SUBAGENT_PENDING_MAX_QUIET));
    }
    // No timestamp means no opinion: don't second-guess the status.
    sub.status == HerdStatus::Working
        && sub
            .last_activity
            .map_or(true, |at| quiet_for(at, SUBAGENT_ACTIVITY_WINDOW))
}

/// Join filesystem-discovered Claude sessions to detected panes.
///
/// Binding is by pid first (exact, via the pane's process tree), then by cwd
/// as a fallback — but only when the cwd match is *unique*. Two agents of the
/// True when a pane title is a generic shell or host-shim name that would
/// make a worse label for an agent than the session id itself.
///
/// Windows panes default to titles like `cmd.exe`, and a WSL pane reports
/// `wslhost.exe`; neither tells the user which agent they are looking at.
fn is_generic_pane_title(title: &str) -> bool {
    matches!(
        title
            .trim()
            .trim_end_matches(".exe")
            .to_ascii_lowercase()
            .as_str(),
        "bash"
            | "cmd"
            | "fish"
            | "nu"
            | "powershell"
            | "pwsh"
            | "sh"
            | "tgzterminal"
            | "wezterm"
            | "wezterm-gui"
            | "wsl"
            | "wslhost"
            | "wslrelay"
            | "ubuntu"
            | "zsh"
    )
}

/// same vendor in the same directory are genuinely ambiguous, and guessing
/// would point Stop at the wrong pane; such a session stays unbound instead.
pub fn join_sessions_with_panes(
    sessions: Vec<VendorSession>,
    panes: Vec<PaneAgentRow>,
) -> Vec<HerdAgent> {
    // Only the freshness guards read this, and both treat an absent timestamp
    // as "no opinion", so the join stays deterministic for fixtures that do not
    // set one.
    let now = SystemTime::now();
    let mut sessions = sessions;
    // Oldest first, so binding is deterministic regardless of readdir order.
    sessions.sort_by(|a, b| {
        a.started_at
            .cmp(&b.started_at)
            .then_with(|| a.pid.cmp(&b.pid))
    });

    let mut claimed: HashSet<PaneId> = HashSet::new();
    let mut agents = Vec::with_capacity(sessions.len() + panes.len());

    for session in sessions {
        let bound = bind_by_hint(&session, &panes, &claimed)
            .or_else(|| bind_by_pid(&session, &panes, &claimed))
            .or_else(|| bind_by_cwd(&session, &panes, &claimed));
        if let Some(pane_id) = bound {
            claimed.insert(pane_id);
        }
        let pane = bound.and_then(|id| panes.iter().find(|row| row.pane_id == id));

        agents.push(HerdAgent {
            retry_error: session.retry_error.clone(),
            name: session
                .name
                .clone()
                .or_else(|| {
                    pane.map(|p| p.title.clone())
                        .filter(|title| !is_generic_pane_title(title))
                })
                .unwrap_or_else(|| session.session_id.clone()),
            provider: session.vendor.adapter_id().to_string(),
            vendor: session.vendor.clone(),
            // A bound pane is the live screen; the session status is inferred
            // from how recently the transcript was written, which keeps
            // reporting `Working` for a session that has already finished and
            // has no way to observe it going idle. Only fall back to the
            // session when the pane could not say.
            status: match pane.filter(|p| p.program_reported && p.status != HerdStatus::Unknown) {
                // The program reported this itself over OSC 7501, children and
                // turn end included; only a human-gated call outranks it.
                Some(reported) => promote_awaiting_human(reported.status, session.turn),
                None => {
                    let resolved = match pane.map(|p| p.status) {
                        Some(HerdStatus::Unknown) | None => session.status,
                        Some(live) => live,
                    };
                    // A subagent runs inside its parent's process, so the parent's
                    // screen can sit at a prompt -- and read as idle -- for the
                    // whole time one is working. Without this the pane status wins
                    // and the only signal that anything is happening is a line of
                    // text in the herd section.
                    let escalated = escalate_for_subagents(resolved, &session.subagents, now);
                    // A signed-off turn outranks both of the guesses above. The
                    // pane status is inferred from pixels and the session status is
                    // the agent's own unverifiable self-report; neither can observe
                    // a turn ending, which is why a finished agent used to sit at
                    // `working` indefinitely. The transcript can, so it wins --
                    // except over a subagent we can see is still going, and never
                    // over `Blocked`, where a human is the bottleneck.
                    let vetoed =
                        veto_finished_turn(escalated, session.turn, &session.subagents, now);
                    // Last, and above everything: a question or a plan waiting to
                    // be approved is not a turn that ended, it is a turn that is
                    // held open on the human. Nothing the screen or the session
                    // file says can outrank that.
                    promote_awaiting_human(vetoed, session.turn)
                }
            },
            status_reported: pane.is_some_and(|p| p.program_reported),
            blocked_reason: session.blocked_reason.clone(),
            model: session
                .model
                .clone()
                .or_else(|| pane.and_then(|p| p.model.clone())),
            project_root: session
                .project_root
                .clone()
                .or_else(|| pane.and_then(|p| p.project_root.clone()))
                // Most vendor stores record no root at all, and an agent with
                // no root escapes project scoping entirely.
                .or_else(|| project_root_for(&session.cwd)),
            cwd: Some(session.cwd.clone()),
            git_branch: pane.and_then(|p| p.git_branch.clone()),
            pid: Some(session.pid),
            pane_id: bound,
            // An empty id is "not reported", not an id equal to "".
            session_id: (!session.session_id.is_empty()).then(|| session.session_id.clone()),
            started_at: session.started_at,
            status_changed_at: session.status_changed_at,
            subagents: session.subagents,
            activity: session
                .activity
                .or_else(|| pane.and_then(|p| p.activity.clone())),
            input_tokens: session
                .input_tokens
                .or_else(|| pane.and_then(|p| p.input_tokens)),
            output_tokens: session
                .output_tokens
                .or_else(|| pane.and_then(|p| p.output_tokens)),
            context_percent: session
                .context_percent
                .or_else(|| pane.and_then(|p| p.context_percent)),
            last_turn_at: session.last_turn_at,
            cost: session
                .cost
                .clone()
                .or_else(|| pane.and_then(|p| p.cost.clone())),
            can_attach: pane.is_some_and(|p| p.can_attach),
            can_open_logs: pane.is_some_and(|p| p.can_open_logs),
            origin: session.origin.clone(),
            home: session.home.clone(),
        });
    }

    // Panes no session accounted for: every non-Claude vendor, plus any Claude
    // pane whose session file we could not read.
    for row in panes {
        if claimed.contains(&row.pane_id) {
            continue;
        }
        let vendor = row
            .provider
            .as_deref()
            .and_then(|p| match p {
                "claude" => Some(AgentVendor::Claude),
                "codex" => Some(AgentVendor::Codex),
                "copilot" => Some(AgentVendor::Copilot),
                "opencode" => Some(AgentVendor::OpenCode),
                "gemini" => Some(AgentVendor::Gemini),
                "cursor" => Some(AgentVendor::Cursor),
                "amp" => Some(AgentVendor::Amp),
                "antigravity" => Some(AgentVendor::Antigravity),
                _ => None,
            })
            .unwrap_or_else(|| AgentVendor::Custom(row.provider.clone().unwrap_or_default()));
        agents.push(HerdAgent {
            retry_error: None,
            name: row.title.clone(),
            provider: row.provider.clone().unwrap_or_default(),
            vendor,
            status: row.status,
            blocked_reason: None,
            model: row.model.clone(),
            cwd: row.cwd.clone(),
            project_root: row.project_root.clone(),
            git_branch: row.git_branch.clone(),
            pid: None,
            pane_id: Some(row.pane_id),
            session_id: row.session_id.clone(),
            started_at: None,
            status_changed_at: None,
            subagents: Vec::new(),
            activity: row.activity,
            input_tokens: row.input_tokens,
            output_tokens: row.output_tokens,
            context_percent: row.context_percent,
            last_turn_at: None,
            cost: row.cost,
            can_attach: row.can_attach,
            can_open_logs: row.can_open_logs,
            origin: vendor::SessionOrigin::Host,
            home: None,
            status_reported: row.program_reported,
        });
    }

    agents
}

/// The pane the session's own process named in its environment. Exact, so it
/// outranks the pid and cwd guesses; it is how two WSL agents started in one
/// directory each find their own pane.
fn bind_by_hint(
    session: &VendorSession,
    panes: &[PaneAgentRow],
    claimed: &HashSet<PaneId>,
) -> Option<PaneId> {
    let hint = session.pane_hint?;
    panes
        .iter()
        .find(|row| row.pane_id == hint && !claimed.contains(&row.pane_id))
        .map(|row| row.pane_id)
}

fn bind_by_pid(
    session: &VendorSession,
    panes: &[PaneAgentRow],
    claimed: &HashSet<PaneId>,
) -> Option<PaneId> {
    panes
        .iter()
        .find(|row| !claimed.contains(&row.pane_id) && row.pids.contains(&session.pid))
        .map(|row| row.pane_id)
}

fn bind_by_cwd(
    session: &VendorSession,
    panes: &[PaneAgentRow],
    claimed: &HashSet<PaneId>,
) -> Option<PaneId> {
    let mut candidates = panes.iter().filter(|row| {
        !claimed.contains(&row.pane_id)
            && row.cwd.as_deref() == Some(session.cwd.as_path())
            // A pane whose vendor is known must match; an undetected provider
            // stays eligible, since pane detection is the weaker signal.
            && match row.provider.as_deref() {
                None => true,
                Some(provider) => provider == session.vendor.adapter_id(),
            }
            // Only bind when cwd is non-empty — an empty cwd is a sentinel,
            // not a real match, and would wrongly collapse every session onto
            // the first pane with no cwd.
            && !session.cwd.as_os_str().is_empty()
    });
    let first = candidates.next()?;
    // Ambiguous: refuse to guess rather than aim Stop at the wrong pane.
    if candidates.next().is_some() {
        return None;
    }
    Some(first.pane_id)
}

/// Which agents the overview shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HerdView {
    /// Only agents belonging to the active pane's project.
    CurrentProject,
    /// Everything, grouped by project.
    AllGrouped,
}

impl HerdView {
    pub fn toggled(self) -> Self {
        match self {
            Self::CurrentProject => Self::AllGrouped,
            Self::AllGrouped => Self::CurrentProject,
        }
    }
}

/// A project's worth of agents.
#[derive(Clone, Debug, PartialEq)]
pub struct HerdGroup {
    pub label: String,
    /// Header is only worth drawing when more than one group is on screen.
    pub show_header: bool,
    pub agents: Vec<HerdAgent>,
}

/// Filter and group agents for display.
///
/// In `CurrentProject` view an agent belongs to the current project when its
/// project root matches, or — for an agent with no discoverable root — when
/// its cwd sits inside the current project.
pub fn group_by_project(
    agents: Vec<HerdAgent>,
    view: HerdView,
    current_project: Option<&Path>,
) -> Vec<HerdGroup> {
    match view {
        HerdView::CurrentProject => {
            let mut agents: Vec<HerdAgent> = match current_project {
                Some(root) => agents
                    .into_iter()
                    .filter(|agent| belongs_to_project(agent, root))
                    .collect(),
                // No project context: showing nothing would look broken, so
                // fall back to the full list.
                None => agents,
            };
            sort_agents(&mut agents);
            let label = current_project
                .and_then(|root| root.file_name())
                .map(|name| name.to_string_lossy().into_owned())
                .or_else(|| agents.first().map(|agent| agent.project_label()))
                .unwrap_or_else(|| "—".to_string());
            vec![HerdGroup {
                label,
                show_header: false,
                agents,
            }]
        }
        HerdView::AllGrouped => {
            let mut groups: Vec<HerdGroup> = Vec::new();
            for agent in agents {
                let label = agent.project_label();
                match groups.iter_mut().find(|group| group.label == label) {
                    Some(group) => group.agents.push(agent),
                    None => groups.push(HerdGroup {
                        label,
                        show_header: true,
                        agents: vec![agent],
                    }),
                }
            }
            for group in &mut groups {
                sort_agents(&mut group.agents);
            }
            // Projects that need attention float up; ties by name so the list
            // doesn't reshuffle under the cursor between refreshes.
            groups.sort_by(|a, b| {
                let a_key = a
                    .agents
                    .first()
                    .map(|x| x.status)
                    .unwrap_or(HerdStatus::Unknown);
                let b_key = b
                    .agents
                    .first()
                    .map(|x| x.status)
                    .unwrap_or(HerdStatus::Unknown);
                a_key.cmp(&b_key).then_with(|| a.label.cmp(&b.label))
            });
            groups
        }
    }
}

fn belongs_to_project(agent: &HerdAgent, root: &Path) -> bool {
    if let Some(agent_root) = agent.project_root.as_deref() {
        return agent_root == root;
    }
    agent
        .cwd
        .as_deref()
        .map(|cwd| cwd.starts_with(root))
        .unwrap_or(false)
}

/// Attention first, then stable by name so refreshes don't move rows around.
fn sort_agents(agents: &mut [HerdAgent]) {
    agents.sort_by(|a, b| {
        a.status
            .cmp(&b.status)
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.pid.cmp(&b.pid))
    });
}

/// Where a vendor's transcript for one session can be read from.
///
/// This is the single vendor-neutral decision point for "can we show this
/// agent's transcript, and how" — consumed by the Log overlay
/// (`overlay/agent_log.rs`) and the sidebar's Transcript row action
/// (`termwindow/mouseevent.rs`). Neither call site should match on a vendor
/// string of its own; add a new vendor here instead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TranscriptSource {
    /// A real per-session file on disk that can be revealed or re-read.
    File(PathBuf),
    /// No per-session file: the vendor keeps everything in one store that has
    /// to be queried live (OpenCode's single `opencode.db`).
    Live,
    /// This vendor exposes no readable transcript.
    None,
}

/// Resolve [`TranscriptSource`] for one agent, reading `$HOME` for the
/// vendor-specific stores that need it.
pub fn transcript_source(
    provider: &str,
    session_id: Option<&str>,
    cwd: Option<&Path>,
) -> TranscriptSource {
    let Some(home) = dirs_home() else {
        return TranscriptSource::None;
    };
    transcript_source_at(&home, provider, session_id, cwd)
}

/// [`transcript_source`] for a herd agent, looked up under the home its
/// session was found in.
///
/// A WSL session's transcript lives under the distro's home (the UNC path),
/// not under this machine's: resolving it against `$HOME` found nothing, so
/// the Log and Transcript actions were dead for every agent running in WSL.
pub fn transcript_source_for(
    provider: &str,
    session_id: Option<&str>,
    cwd: Option<&Path>,
    home: Option<&Path>,
) -> TranscriptSource {
    match home {
        Some(home) => transcript_source_at(home, provider, session_id, cwd),
        None => transcript_source(provider, session_id, cwd),
    }
}

/// Same as [`transcript_source`] but with an injectable `home`, so tests
/// don't depend on the real `$HOME` of whatever machine runs them.
fn transcript_source_at(
    home: &Path,
    provider: &str,
    session_id: Option<&str>,
    cwd: Option<&Path>,
) -> TranscriptSource {
    match provider {
        "claude" => match (session_id, cwd) {
            (Some(session_id), Some(cwd)) => {
                match claude::session_transcript_path(home, cwd, session_id) {
                    Some(path) => TranscriptSource::File(path),
                    None => TranscriptSource::None,
                }
            }
            _ => TranscriptSource::None,
        },
        // OpenCode keeps every session in one opencode.db with no per-session
        // file; the Log overlay queries it live instead of reading a path.
        "opencode" => TranscriptSource::Live,
        "codex" => match session_id.and_then(|id| codex::find_transcript_path(home, id)) {
            Some(path) => TranscriptSource::File(path),
            None => TranscriptSource::None,
        },
        "copilot" => match session_id {
            Some(id) => TranscriptSource::File(copilot::session_events_path(home, id)),
            None => TranscriptSource::None,
        },
        "antigravity" => match session_id {
            Some(id) => TranscriptSource::File(antigravity::transcript_path(home, id)),
            None => TranscriptSource::None,
        },
        _ => TranscriptSource::None,
    }
}

/// The user's home directory.
///
/// `dirs_next::home_dir`, not `$HOME`: that variable is a unix convention and is
/// normally unset on Windows, where it would make every caller here silently
/// decide the user has no home -- so transcript lookup returned `None` for every
/// agent and the Log action was dead on that platform.
fn dirs_home() -> Option<PathBuf> {
    dirs_next::home_dir()
}

/// Walk up from `dir` looking for a repo root.
///
/// Handles the `.git`-as-a-file case so linked worktrees resolve to their own
/// checkout rather than the parent repo — worktrees are separate spaces.
///
/// The sidebar's `find_vcs_head` walks the same way but also stops at an SVN
/// working copy, which a project root deliberately ignores; for git the two
/// always pick the same directory.
pub fn project_root_for(dir: &Path) -> Option<PathBuf> {
    let mut dir = dir;
    loop {
        if dir.join(".git").exists() {
            return Some(dir.to_path_buf());
        }
        dir = dir.parent()?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pane(pane_id: PaneId, provider: &str, pids: &[u32]) -> PaneAgentRow {
        PaneAgentRow {
            pane_id,
            provider: Some(provider.to_string()),
            title: format!("pane-{pane_id}"),
            status: HerdStatus::Working,
            model: None,
            session_id: None,
            cwd: Some(PathBuf::from("/repo")),
            project_root: Some(PathBuf::from("/repo")),
            git_branch: None,
            pids: pids.iter().copied().collect(),
            input_tokens: None,
            output_tokens: None,
            context_percent: None,
            cost: None,
            activity: None,
            can_attach: true,
            can_open_logs: true,
            program_reported: false,
        }
    }

    fn session(pid: u32, name: &str, cwd: &str) -> VendorSession {
        VendorSession {
            retry_error: None,
            origin: crate::agent_herd::vendor::SessionOrigin::Host,
            home: None,
            pane_hint: None,
            pid,
            interactive: true,
            vendor: AgentVendor::Claude,
            session_id: format!("session-{pid}"),
            cwd: PathBuf::from(cwd),
            project_root: Some(PathBuf::from(cwd)),
            name: Some(name.to_string()),
            model: None,
            turn: TurnState::Unknown,
            status: HerdStatus::Working,
            blocked_reason: None,
            started_at: Some(SystemTime::UNIX_EPOCH + Duration::from_secs(pid as u64)),
            status_changed_at: None,
            subagents: Vec::new(),
            activity: None,
            input_tokens: None,
            output_tokens: None,
            context_percent: None,
            last_turn_at: None,
            cost: None,
        }
    }

    fn agent(name: &str, status: HerdStatus, root: &str) -> HerdAgent {
        HerdAgent {
            retry_error: None,
            name: name.to_string(),
            provider: "claude".to_string(),
            vendor: AgentVendor::Claude,
            status,
            blocked_reason: None,
            model: None,
            cwd: Some(PathBuf::from(root)),
            project_root: Some(PathBuf::from(root)),
            git_branch: None,
            pid: None,
            pane_id: Some(1),
            session_id: None,
            started_at: None,
            status_changed_at: None,
            subagents: Vec::new(),
            activity: None,
            input_tokens: None,
            output_tokens: None,
            context_percent: None,
            last_turn_at: None,
            cost: None,
            can_attach: true,
            can_open_logs: true,
            origin: vendor::SessionOrigin::Host,
            home: None,
            status_reported: false,
        }
    }

    #[test]
    fn claude_status_vocabulary_maps_to_herd_status() {
        assert_eq!(status_from_claude("busy", None), HerdStatus::Working);
        assert_eq!(status_from_claude("idle", None), HerdStatus::Idle);
        assert_eq!(
            status_from_claude("waiting", Some("permission prompt")),
            HerdStatus::Blocked
        );
        assert_eq!(status_from_claude("thinking", None), HerdStatus::Working);
        assert_eq!(status_from_claude("compacting", None), HerdStatus::Working);
        assert_eq!(status_from_claude("BUSY", None), HerdStatus::Working);
    }

    #[test]
    fn unknown_claude_status_with_a_reason_still_reads_blocked() {
        // The status vocabulary is an undocumented internal; a block reason is
        // the signal we must not drop when the vocabulary drifts.
        assert_eq!(
            status_from_claude("hibernating", Some("input needed")),
            HerdStatus::Blocked
        );
        assert_eq!(status_from_claude("hibernating", None), HerdStatus::Unknown);
        assert_eq!(status_from_claude("", None), HerdStatus::Unknown);
    }

    #[test]
    fn signed_off_subagent_transcript_is_done() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000);
        assert_eq!(
            subagent_status(Some("assistant"), Some("end_turn"), None, now),
            HerdStatus::Done
        );
    }

    #[test]
    fn recently_written_subagent_transcript_is_working() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000);
        let mtime = now - Duration::from_secs(2);
        assert_eq!(
            subagent_status(Some("user"), None, Some(mtime), now),
            HerdStatus::Working
        );
        assert_eq!(
            subagent_status(Some("assistant"), Some("tool_use"), Some(mtime), now),
            HerdStatus::Working
        );
    }

    #[test]
    fn quiet_unsigned_subagent_transcript_is_unknown_not_done() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000);
        let stale = now - Duration::from_secs(600);
        assert_eq!(
            subagent_status(Some("user"), None, Some(stale), now),
            HerdStatus::Unknown
        );
        // Unparsable tail must degrade, never panic or claim completion.
        assert_eq!(subagent_status(None, None, None, now), HerdStatus::Unknown);
    }

    #[test]
    fn mtime_in_the_future_does_not_panic() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000);
        let future = now + Duration::from_secs(60);
        assert_eq!(
            subagent_status(Some("user"), None, Some(future), now),
            HerdStatus::Unknown
        );
    }

    #[test]
    fn session_binds_to_the_pane_owning_its_pid() {
        let agents = join_sessions_with_panes(
            vec![session(4242, "alpha", "/repo")],
            vec![pane(7, "claude", &[100, 4242, 4243])],
        );
        assert_eq!(agents.len(), 1);
        assert_eq!(agents[0].pane_id, Some(7));
        assert_eq!(agents[0].name, "alpha");
        assert!(agents[0].can_stop());
    }

    #[test]
    fn session_falls_back_to_a_unique_cwd_match() {
        let mut row = pane(9, "claude", &[]);
        row.cwd = Some(PathBuf::from("/repo"));
        let agents = join_sessions_with_panes(vec![session(1, "alpha", "/repo")], vec![row]);
        assert_eq!(agents[0].pane_id, Some(9));
    }

    #[test]
    fn ambiguous_cwd_match_leaves_the_session_unbound() {
        // Two claude panes in one directory: binding either would risk
        // sending Ctrl-C to the wrong agent.
        let agents = join_sessions_with_panes(
            vec![session(1, "alpha", "/repo")],
            vec![pane(1, "claude", &[]), pane(2, "claude", &[])],
        );
        let alpha = agents.iter().find(|a| a.name == "alpha").unwrap();
        assert_eq!(alpha.pane_id, None);
        assert!(!alpha.can_stop());
        // Both panes still show up on their own.
        assert_eq!(agents.len(), 3);
    }

    #[test]
    fn pane_hints_split_two_agents_in_one_directory() {
        // Two WSL claude sessions in one cwd: their pids mean nothing to the
        // panes, and cwd alone is ambiguous. The environment says which is which.
        let mut alpha = session(1, "alpha", "/repo");
        alpha.pane_hint = Some(2);
        let mut beta = session(2, "beta", "/repo");
        beta.pane_hint = Some(1);
        let agents = join_sessions_with_panes(
            vec![alpha, beta],
            vec![pane(1, "claude", &[]), pane(2, "claude", &[])],
        );
        let find = |name: &str| agents.iter().find(|a| a.name == name).unwrap().pane_id;
        assert_eq!(find("alpha"), Some(2));
        assert_eq!(find("beta"), Some(1));
        assert_eq!(agents.len(), 2);
    }

    #[test]
    fn a_pane_is_never_bound_to_two_sessions() {
        let agents = join_sessions_with_panes(
            vec![session(10, "alpha", "/repo"), session(11, "beta", "/repo")],
            vec![pane(5, "claude", &[10, 11])],
        );
        let bound: Vec<_> = agents.iter().filter_map(|a| a.pane_id).collect();
        assert_eq!(bound, vec![5]);
        // Oldest session wins the pane; the other is left unbound.
        let alpha = agents.iter().find(|a| a.name == "alpha").unwrap();
        assert_eq!(alpha.pane_id, Some(5));
        let beta = agents.iter().find(|a| a.name == "beta").unwrap();
        assert_eq!(beta.pane_id, None);
    }

    fn background_sub(
        status: HerdStatus,
        pending: bool,
        quiet: Duration,
        now: SystemTime,
    ) -> HerdSubagent {
        HerdSubagent {
            agent_id: "bg-1".to_string(),
            agent_type: "Explore".to_string(),
            description: "run the test suite".to_string(),
            status,
            depth: 1,
            last_activity: Some(now - quiet),
            pending,
        }
    }

    /// A background agent spends minutes inside one tool call with its
    /// transcript silent. While the parent has not been handed its result, it
    /// is working by the parent's own account.
    #[test]
    fn a_pending_background_agent_counts_as_working_through_a_long_silence() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(100_000);
        let five_min = Duration::from_secs(300);
        assert!(subagent_is_working(
            &background_sub(HerdStatus::Unknown, true, five_min, now),
            now
        ));
        assert!(
            !subagent_is_working(
                &background_sub(HerdStatus::Unknown, false, five_min, now),
                now
            ),
            "without the parent's account, ten quiet seconds still end it"
        );
        assert!(
            !subagent_is_working(
                &background_sub(HerdStatus::Done, true, Duration::ZERO, now),
                now
            ),
            "a signed-off agent is done, whatever the parent has been told"
        );
        assert!(
            !subagent_is_working(
                &background_sub(HerdStatus::Unknown, true, SUBAGENT_PENDING_MAX_QUIET, now),
                now
            ),
            "a notification that never lands must not spin the row forever"
        );
        let node = |id: &str, status, age: Option<u64>, children| SubagentNode {
            agent_id: id.to_string(),
            agent_type: "Task".to_string(),
            description: id.to_string(),
            status,
            depth: 1,
            last_activity: age.map(|secs| now - Duration::from_secs(secs)),
            children,
            events: Vec::new(),
        };
        let hour = Duration::from_secs(3600);
        let mut tree = vec![
            node("old-done", HerdStatus::Done, Some(90_000), vec![]),
            node("old-unknown", HerdStatus::Unknown, Some(7200), vec![]),
            node("fresh-done", HerdStatus::Done, Some(60), vec![]),
            node("old-working", HerdStatus::Working, Some(90_000), vec![]),
            node("no-time", HerdStatus::Done, None, vec![]),
            node(
                "parent",
                HerdStatus::Working,
                Some(10),
                vec![node("old-child", HerdStatus::Done, Some(7200), vec![])],
            ),
        ];
        prune_finished_subagents(&mut tree, hour, now);
        let kept: Vec<&str> = tree.iter().map(|n| n.agent_id.as_str()).collect();
        assert_eq!(kept, vec!["fresh-done", "old-working", "no-time", "parent"]);
        assert!(tree[3].children.is_empty(), "pruned at every depth");

        let mut unknown_time = background_sub(HerdStatus::Working, true, Duration::ZERO, now);
        unknown_time.last_activity = None;
        assert!(
            !subagent_is_working(&unknown_time, now),
            "a pending agent with no transcript time has nothing to bound it"
        );
    }

    /// The bug this guards: the parent signs off its turn the moment it
    /// launches background agents, and the veto used to stop the row as soon
    /// as an agent went ten seconds without writing.
    #[test]
    fn a_pending_background_agent_survives_the_veto_and_staleness() {
        let now = SystemTime::now();
        let quiet = background_sub(HerdStatus::Unknown, true, Duration::from_secs(120), now);
        assert_eq!(
            veto_finished_turn(
                HerdStatus::Working,
                TurnState::Finished,
                std::slice::from_ref(&quiet),
                now
            ),
            HerdStatus::Working
        );
        assert_eq!(
            escalate_for_subagents(HerdStatus::Idle, std::slice::from_ref(&quiet), now),
            HerdStatus::Working,
            "a parent idle at its prompt is promoted"
        );

        let mut parent = agent("parent", HerdStatus::Working, "/repo");
        parent.activity = Some(HerdActivity {
            recent: vec![HerdEvent {
                at: Some(now - Duration::from_secs(600)),
                kind: HerdEventKind::Tool,
                content: HerdContent::SingleLine("Bash cargo test".to_string()),
                tool_use_id: None,
                parent_id: None,
            }],
            ..HerdActivity::default()
        });
        assert_eq!(
            parent.display_status(now),
            HerdDisplayStatus::WaitingForInput,
            "ten quiet minutes alone make a working row stale"
        );
        parent.subagents = vec![quiet];
        assert_eq!(parent.display_status(now), HerdDisplayStatus::Working);
        parent.subagents.clear();
        parent.status_reported = true;
        assert_eq!(
            parent.display_status(now),
            HerdDisplayStatus::Working,
            "the program's own report is never stale"
        );
    }

    /// A pane whose program reports over OSC 7501 has already accounted for
    /// its children and its turn ending; the transcript must not overrule it.
    #[test]
    fn a_program_reported_status_is_not_second_guessed_by_the_transcript() {
        let mut finished = session(42, "parent", "/repo");
        finished.turn = TurnState::Finished;
        let mut reported = pane(7, "claude", &[42]);
        reported.status = HerdStatus::Working;
        reported.program_reported = true;
        let agents = join_sessions_with_panes(vec![finished.clone()], vec![reported.clone()]);
        assert_eq!(agents[0].status, HerdStatus::Working);
        assert!(agents[0].status_reported);

        // Without the report, the same pair is vetoed to idle.
        let mut guessed = reported.clone();
        guessed.program_reported = false;
        let agents = join_sessions_with_panes(vec![finished.clone()], vec![guessed]);
        assert_eq!(agents[0].status, HerdStatus::Idle);

        // A human-gated call still outranks the report.
        let mut held = finished;
        held.turn = TurnState::AwaitingHuman;
        let agents = join_sessions_with_panes(vec![held], vec![reported]);
        assert_eq!(agents[0].status, HerdStatus::Blocked);
    }

    /// A vendor's own `busy` cannot be aged out -- it carries no timestamp we
    /// can trust -- so the transcript's sign-off is what has to overrule it.
    #[test]
    fn a_finished_turn_overrules_a_working_status() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(10_000);
        assert_eq!(
            veto_finished_turn(HerdStatus::Working, TurnState::Finished, &[], now),
            HerdStatus::Idle,
            "the agent signed off; `busy` is stale"
        );
        assert_eq!(
            veto_finished_turn(HerdStatus::Working, TurnState::Working, &[], now),
            HerdStatus::Working
        );
        assert_eq!(
            veto_finished_turn(HerdStatus::Working, TurnState::Unknown, &[], now),
            HerdStatus::Working,
            "no boundary read means no opinion, not a demotion"
        );
        // A human is the bottleneck; a finished turn does not change that.
        assert_eq!(
            veto_finished_turn(HerdStatus::Blocked, TurnState::Finished, &[], now),
            HerdStatus::Blocked
        );

        // The parent signs off while a subagent it spawned is still running.
        let live_sub = HerdSubagent {
            agent_id: "sub-1".to_string(),
            agent_type: "Explore".to_string(),
            description: "read the sidebar".to_string(),
            status: HerdStatus::Working,
            depth: 1,
            last_activity: Some(now),
            pending: false,
        };
        assert_eq!(
            veto_finished_turn(
                HerdStatus::Working,
                TurnState::Finished,
                std::slice::from_ref(&live_sub),
                now
            ),
            HerdStatus::Working,
            "a live subagent survives the veto"
        );
    }

    /// A held turn outranks everything the screen or the session file can say:
    /// the agent is not working and it is not idle, it is standing in front of a
    /// question nobody has answered.
    #[test]
    fn awaiting_human_promotes_to_blocked() {
        for status in [HerdStatus::Working, HerdStatus::Idle, HerdStatus::Unknown] {
            assert_eq!(
                promote_awaiting_human(status, TurnState::AwaitingHuman),
                HerdStatus::Blocked,
                "{status:?} yields to a pending human-gated call"
            );
        }
        // Already there, or already retired by the view.
        assert_eq!(
            promote_awaiting_human(HerdStatus::Blocked, TurnState::AwaitingHuman),
            HerdStatus::Blocked
        );
        assert_eq!(
            promote_awaiting_human(HerdStatus::Done, TurnState::AwaitingHuman),
            HerdStatus::Done
        );
        // Every other turn state leaves the status exactly as it found it.
        for turn in [TurnState::Working, TurnState::Finished, TurnState::Unknown] {
            assert_eq!(
                promote_awaiting_human(HerdStatus::Working, turn),
                HerdStatus::Working
            );
        }
    }

    /// The window is 10s of *wall clock*, not 10s measured whenever the scan
    /// happened to run and then cached indefinitely.
    #[test]
    fn a_quiet_subagent_stops_counting_as_working() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(10_000);
        let mut sub = HerdSubagent {
            agent_id: "sub-1".to_string(),
            agent_type: "Explore".to_string(),
            description: "read the sidebar".to_string(),
            status: HerdStatus::Working,
            depth: 1,
            last_activity: Some(now),
            pending: false,
        };
        assert!(subagent_is_working(&sub, now));

        sub.last_activity = Some(now - SUBAGENT_ACTIVITY_WINDOW - Duration::from_secs(1));
        assert!(
            !subagent_is_working(&sub, now),
            "a `Working` status from an old scan is not work now"
        );

        // No timestamp means no opinion: don't second-guess the status.
        sub.last_activity = None;
        assert!(subagent_is_working(&sub, now));

        sub.last_activity = Some(now);
        sub.status = HerdStatus::Done;
        assert!(!subagent_is_working(&sub, now));
    }

    /// The end of the chain the sidebar bug ran through: the pane's screen said
    /// `Working` (its dialog footer says `Esc to cancel`), and the pane wins in
    /// the join -- so only the transcript could correct it.
    #[test]
    fn a_pending_question_blocks_a_row_the_pane_calls_working() {
        let mut busy_pane = pane(7, "claude", &[4242]);
        busy_pane.status = HerdStatus::Working;
        let mut held = session(4242, "alpha", "/repo");
        held.turn = TurnState::AwaitingHuman;

        let agents = join_sessions_with_panes(vec![held.clone()], vec![busy_pane.clone()]);
        assert_eq!(agents[0].status, HerdStatus::Blocked);
        assert_eq!(
            agents[0].display_status(SystemTime::now()),
            HerdDisplayStatus::NeedsApproval
        );

        // A working subagent does not rescue it, unlike the finished-turn veto:
        // nothing the children do can answer the question for the human.
        held.subagents = vec![HerdSubagent {
            agent_id: "sub-1".to_string(),
            agent_type: "Explore".to_string(),
            description: "still reading".to_string(),
            status: HerdStatus::Working,
            depth: 1,
            last_activity: None,
            pending: false,
        }];
        let agents = join_sessions_with_panes(vec![held], vec![busy_pane]);
        assert_eq!(agents[0].status, HerdStatus::Blocked);
    }

    #[test]
    fn a_working_subagent_keeps_its_parent_working() {
        let mut sub = HerdSubagent {
            agent_id: "sub-1".to_string(),
            agent_type: "Explore".to_string(),
            description: "read the sidebar".to_string(),
            status: HerdStatus::Working,
            depth: 1,
            last_activity: None,
            pending: false,
        };

        // The parent's screen sits at a prompt while the subagent works, so the
        // pane reports idle and used to win outright.
        let mut idle_pane = pane(7, "claude", &[4242]);
        idle_pane.status = HerdStatus::Idle;
        let mut with_sub = session(4242, "alpha", "/repo");
        with_sub.subagents = vec![sub.clone()];
        let agents = join_sessions_with_panes(vec![with_sub.clone()], vec![idle_pane.clone()]);
        assert_eq!(agents[0].status, HerdStatus::Working);

        // No subagent working: the pane's own reading stands.
        sub.status = HerdStatus::Done;
        let mut done_sub = session(4242, "alpha", "/repo");
        done_sub.subagents = vec![sub];
        let agents = join_sessions_with_panes(vec![done_sub], vec![idle_pane.clone()]);
        assert_eq!(agents[0].status, HerdStatus::Idle);

        // Blocked outranks working: the human is the bottleneck either way.
        let mut blocked_pane = idle_pane;
        blocked_pane.status = HerdStatus::Blocked;
        let agents = join_sessions_with_panes(vec![with_sub], vec![blocked_pane]);
        assert_eq!(agents[0].status, HerdStatus::Blocked);
    }

    #[test]
    fn unmatched_panes_become_rows_so_other_vendors_appear() {
        let agents = join_sessions_with_panes(vec![], vec![pane(3, "codex", &[])]);
        assert_eq!(agents.len(), 1);
        assert_eq!(agents[0].provider, "codex");
        assert_eq!(agents[0].pane_id, Some(3));
        assert_eq!(agents[0].pid, None);
    }

    #[test]
    fn a_session_without_a_pane_cannot_be_stopped() {
        let agents = join_sessions_with_panes(vec![session(1, "elsewhere", "/other")], vec![]);
        assert_eq!(agents[0].pane_id, None);
        assert!(!agents[0].can_stop());
    }

    #[test]
    fn groups_sort_attention_first_and_are_stable_by_name() {
        let agents = vec![
            agent("zulu", HerdStatus::Idle, "/repo"),
            agent("alpha", HerdStatus::Idle, "/repo"),
            agent("mike", HerdStatus::Blocked, "/repo"),
            agent("bravo", HerdStatus::Done, "/repo"),
            agent("kilo", HerdStatus::Working, "/repo"),
        ];
        let groups = group_by_project(agents, HerdView::CurrentProject, Some(Path::new("/repo")));
        let names: Vec<&str> = groups[0].agents.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, vec!["mike", "kilo", "alpha", "zulu", "bravo"]);
    }

    #[test]
    fn current_project_view_excludes_other_projects() {
        let agents = vec![
            agent("mine", HerdStatus::Working, "/repo"),
            agent("theirs", HerdStatus::Working, "/elsewhere"),
        ];
        let groups = group_by_project(agents, HerdView::CurrentProject, Some(Path::new("/repo")));
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].agents.len(), 1);
        assert_eq!(groups[0].agents[0].name, "mine");
        assert_eq!(groups[0].label, "repo");
        assert!(!groups[0].show_header);
    }

    #[test]
    fn an_agent_without_a_root_belongs_to_a_project_containing_its_cwd() {
        let mut nested = agent("nested", HerdStatus::Working, "/repo");
        nested.project_root = None;
        nested.cwd = Some(PathBuf::from("/repo/crates/inner"));
        let mut outside = agent("outside", HerdStatus::Working, "/repo");
        outside.project_root = None;
        outside.cwd = Some(PathBuf::from("/somewhere/else"));

        let groups = group_by_project(
            vec![nested, outside],
            HerdView::CurrentProject,
            Some(Path::new("/repo")),
        );
        let names: Vec<&str> = groups[0].agents.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, vec!["nested"]);
    }

    #[test]
    fn current_project_view_without_context_shows_everything() {
        let agents = vec![
            agent("mine", HerdStatus::Working, "/repo"),
            agent("theirs", HerdStatus::Working, "/elsewhere"),
        ];
        let groups = group_by_project(agents, HerdView::CurrentProject, None);
        assert_eq!(groups[0].agents.len(), 2);
    }

    #[test]
    fn grouped_view_buckets_by_project_and_floats_attention_up() {
        let agents = vec![
            agent("calm", HerdStatus::Idle, "/aaa"),
            agent("urgent", HerdStatus::Blocked, "/zzz"),
        ];
        let groups = group_by_project(agents, HerdView::AllGrouped, Some(Path::new("/aaa")));
        assert_eq!(groups.len(), 2);
        // Blocked project first, despite sorting last alphabetically.
        assert_eq!(groups[0].label, "zzz");
        assert_eq!(groups[1].label, "aaa");
        assert!(groups[0].show_header);
    }

    #[test]
    fn view_toggles_both_ways() {
        assert_eq!(HerdView::CurrentProject.toggled(), HerdView::AllGrouped);
        assert_eq!(HerdView::AllGrouped.toggled(), HerdView::CurrentProject);
    }

    #[test]
    fn stop_is_refused_for_idle_and_finished_agents() {
        let mut idle = agent("idle", HerdStatus::Idle, "/repo");
        assert!(!idle.can_stop());
        idle.status = HerdStatus::Done;
        assert!(!idle.can_stop());
        idle.status = HerdStatus::Blocked;
        assert!(idle.can_stop());
    }

    #[test]
    fn display_status_surfaces_attention_and_stale_work() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(10_000);
        let mut blocked = agent("blocked", HerdStatus::Blocked, "/repo");
        assert_eq!(
            blocked.display_status(now),
            HerdDisplayStatus::NeedsApproval
        );

        let mut working = agent("working", HerdStatus::Working, "/repo");
        working.activity = Some(HerdActivity {
            current: None,
            recent: vec![HerdEvent {
                at: Some(now - Duration::from_secs(301)),
                kind: HerdEventKind::Assistant,
                content: HerdContent::SingleLine("finished".to_string()),
                tool_use_id: None,
                parent_id: None,
            }],
            subagent_tree: Vec::new(),
        });
        assert_eq!(
            working.display_status(now),
            HerdDisplayStatus::WaitingForInput
        );
        blocked.blocked_reason = Some("permission".to_string());
        assert_eq!(
            blocked.display_status(now),
            HerdDisplayStatus::NeedsApproval
        );
    }

    #[test]
    fn project_label_falls_back_through_root_then_cwd() {
        let mut agent = agent("x", HerdStatus::Idle, "/repo");
        assert_eq!(agent.project_label(), "repo");
        agent.project_root = None;
        agent.cwd = Some(PathBuf::from("/tmp/scratch"));
        assert_eq!(agent.project_label(), "scratch");
        agent.cwd = None;
        assert_eq!(agent.project_label(), "—");
    }

    #[test]
    fn project_root_walks_up_to_the_repo() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("repo");
        let nested = root.join("crates").join("inner");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::create_dir(root.join(".git")).unwrap();
        assert_eq!(project_root_for(&nested), Some(root));
    }

    #[test]
    fn project_root_handles_a_linked_worktree_gitfile() {
        let temp = tempfile::tempdir().unwrap();
        let worktree = temp.path().join("wt");
        std::fs::create_dir_all(&worktree).unwrap();
        // Linked worktrees carry `.git` as a file, and are their own space.
        std::fs::write(
            worktree.join(".git"),
            "gitdir: /elsewhere/.git/worktrees/wt",
        )
        .unwrap();
        assert_eq!(project_root_for(&worktree), Some(worktree));
    }

    #[test]
    fn project_root_is_none_outside_a_repo() {
        let temp = tempfile::tempdir().unwrap();
        assert_eq!(project_root_for(temp.path()), None);
    }

    #[test]
    fn opencode_transcript_is_live() {
        let temp = tempfile::tempdir().unwrap();
        assert_eq!(
            transcript_source_at(temp.path(), "opencode", Some("sess-1"), None),
            TranscriptSource::Live
        );
        // Live doesn't need a cwd at all.
        assert_eq!(
            transcript_source_at(temp.path(), "opencode", Some("sess-1"), None),
            TranscriptSource::Live
        );
    }

    #[test]
    fn claude_transcript_resolves_to_its_session_file() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        let cwd = PathBuf::from("/repo");
        let project_dir = home
            .join(".claude")
            .join("projects")
            .join(claude::encode_project_path(&cwd));
        std::fs::create_dir_all(&project_dir).unwrap();
        std::fs::write(project_dir.join("sess-1.jsonl"), "{}\n").unwrap();

        let expected = claude::session_transcript_path(home, &cwd, "sess-1").unwrap();
        assert_eq!(
            transcript_source_at(home, "claude", Some("sess-1"), Some(&cwd)),
            TranscriptSource::File(expected)
        );
    }

    #[test]
    fn codex_transcript_resolves_by_searching_the_rollout_tree() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        let path = home
            .join(".codex/sessions/2026/08/16")
            .join("rollout-2026-08-16T00-00-00-sess-codex.jsonl");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "{}\n").unwrap();

        assert_eq!(
            transcript_source_at(home, "codex", Some("sess-codex"), None),
            TranscriptSource::File(path)
        );
    }

    #[test]
    fn copilot_transcript_resolves_to_a_deterministic_path() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        assert_eq!(
            transcript_source_at(home, "copilot", Some("sess-copilot"), None),
            TranscriptSource::File(copilot::session_events_path(home, "sess-copilot"))
        );
    }

    #[test]
    fn antigravity_transcript_resolves_to_a_deterministic_path() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        assert_eq!(
            transcript_source_at(home, "antigravity", Some("sess-agy"), None),
            TranscriptSource::File(antigravity::transcript_path(home, "sess-agy"))
        );
    }

    #[test]
    fn unsupported_vendors_have_no_transcript() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        for provider in ["gemini", "cursor", "amp", "nonsense"] {
            assert_eq!(
                transcript_source_at(home, provider, Some("sess-1"), None),
                TranscriptSource::None,
                "provider {provider} should have no transcript source",
            );
        }
    }

    #[test]
    fn missing_identity_never_panics() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        let cwd = PathBuf::from("/repo");

        // Claude needs both session id and cwd.
        assert_eq!(
            transcript_source_at(home, "claude", None, Some(&cwd)),
            TranscriptSource::None
        );
        assert_eq!(
            transcript_source_at(home, "claude", Some("sess-1"), None),
            TranscriptSource::None
        );

        // Codex/Copilot/Antigravity only need a session id, but must not
        // panic when it's missing either.
        assert_eq!(
            transcript_source_at(home, "codex", None, None),
            TranscriptSource::None
        );
        assert_eq!(
            transcript_source_at(home, "copilot", None, None),
            TranscriptSource::None
        );
        assert_eq!(
            transcript_source_at(home, "antigravity", None, None),
            TranscriptSource::None
        );
    }
}

/// Create a registry with all built-in vendor detectors registered.
pub fn default_registry() -> vendor::VendorRegistry {
    let mut registry = vendor::VendorRegistry::new();
    registry.register(Box::new(claude::ClaudeDetector));
    registry.register(Box::new(codex::CodexDetector));
    registry.register(Box::new(copilot::CopilotDetector));
    registry.register(Box::new(opencode::OpenCodeDetector));
    registry.register(Box::new(gemini::GeminiDetector));
    registry.register(Box::new(antigravity::AntigravityDetector));
    registry
}
