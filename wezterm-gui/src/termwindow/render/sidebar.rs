use crate::agent_herd::claude::{self, ProjectDirError as ClaudeLogsPathError};
use crate::agent_herd::vendor::{AgentVendor, SessionOrigin, SessionRoot, VendorSession};
use crate::agent_herd::{
    group_by_project, HerdActivity, HerdAgent, HerdContent, HerdDisplayStatus, HerdEvent,
    HerdEventKind, HerdStatus, HerdView, PaneAgentRow,
};
use crate::colorease::ColorEase;
use crate::quad::TripleLayerQuadAllocator;
use crate::spawn::SpawnWhere;
use crate::tabbar::TabBarItem;
use crate::termwindow::render::corners::{
    BOTTOM_LEFT_ROUNDED_CORNER, BOTTOM_RIGHT_ROUNDED_CORNER, TOP_LEFT_ROUNDED_CORNER,
    TOP_RIGHT_ROUNDED_CORNER,
};
use crate::termwindow::shell_copy::{shell_copy_toast_message, ShellCopyAction};
use crate::termwindow::tgz_last_session::{
    self, LayoutTree, RestoreTab, SnapshotSession, SnapshotSplit, WindowAgents,
};
use crate::termwindow::{
    agent_launch, tgz_footer, wsl_paths, AgentCopyAction, AgentLauncherEntry, AgentRowAction,
    CloseTabMenuAction, CloseTabSource, ExpandedMenuRow, FooterEditAction, NewTabMenuEntry,
    NewTabTarget, OverlayState, PaneCopyAction, PaneToolbeltAction, SidebarContextAction,
    SidebarContextMenuKind, SshQuickLaunchEntry, TermWindowNotif, UIItem, UIItemType,
};
use config::keyassignment::{SpawnCommand, SpawnTabDomain};
use config::{
    brand, default_agent_adapters, dim_srgb, AgentAdapterConfig, AgentAnimationColors,
    AgentLaunchTarget, AgentRemoteBehavior, AgentRingColors, AgentSplitDirection,
    AgentTelemetryField, AgentUiConfig, ConfigHandle, EasingFunction, PaneToolbeltPosition,
    SidebarFooterItem, SidebarPosition, SidebarTabDensity, SidebarTabMetadata,
    SidebarTabTitleSource, SidebarTheme, TabBarColors,
};
use finl_unicode::grapheme_clusters::Graphemes;
use mux::pane::{CachePolicy, Pane, PaneId, SpawnTitlePolicy};
use mux::tab::{PositionedPane, SplitDirection};
use mux::Mux;
use regex::RegexBuilder;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime};
use std::{env, fs};
use termwiz::cell::{grapheme_column_width, unicode_column_width, CellAttributes, Intensity};
use termwiz::surface::{Line, SequenceNo};
use url::Url;
use window::color::LinearRgba;
use window::{MousePress, RectF, WindowOps};

mod assist;
mod commands;
mod modal;
mod search;
mod ssh_setup;
mod swatch;
mod vcs;

pub(crate) use commands::find_git_bash;
use commands::*;
use vcs::*;

const INSET: f32 = 8.;
const GAP: f32 = 4.;
/// The gap between two footer buttons, for the code that drags them.
pub(crate) const FOOTER_GAP: f32 = GAP;
/// How far a coloured tab row's fills lean from the sidebar's surface toward
/// the tab's colour: resting, under the pointer, pressed, active.
const TAB_TINT_REST: f32 = 0.42;
const TAB_TINT_HOVER: f32 = 0.56;
const TAB_TINT_PRESSED: f32 = 0.66;
const TAB_TINT_ACTIVE: f32 = 0.78;
/// Contrast ring, waiting and attention colours keep against a coloured row.
const TAB_TINT_STATUS_CONTRAST: f32 = 3.0;
pub(crate) const PAD_X: f32 = 10.;
const ACTIVE_RAIL_W: f32 = 3.;
/// How far the active tab row's one-pixel edge is mixed from its fill
/// towards the idle text colour.
const ACTIVE_ROW_EDGE_MIX: f32 = 0.25;
const ACTIVE_TEXT_GAP: f32 = 7.;
/// Horizontal step a pane row is inset from its parent tab row.
const PANE_ROW_INDENT: f32 = 14.;
/// Space between the expand chevron and the label that follows it.
const CHEVRON_GAP: f32 = 4.;
const ACTION_ICON_GAP: f32 = 8.;
pub(crate) const RADIUS: f32 = 10.;
/// Corner radius of a floating menu, and of the highlight on one of its rows.
const MENU_RADIUS: f32 = 8.;
const MENU_ROW_RADIUS: f32 = 4.;
/// Soft edges of a floating menu's shadow, innermost first, as alpha.
const MENU_SHADOW_ALPHAS: [f32; 4] = [0.18, 0.11, 0.06, 0.03];
/// Corner radius of the working-agent throbber ring. One step outside
/// [`RADIUS`] so the ring reads as sitting around the row rather than on it.
const RING_RADIUS: f32 = 11.;
const CLOSE_ZONE_W: f32 = 34.;
/// Copy affordance on a sidebar tab row.
///
/// `nf-fa-copy`, from `SymbolsNerdFontMono`, which ships inside the bundle and
/// is appended to the fallback list unconditionally (`config/src/font.rs`).
/// That is why this is a private-use codepoint rather than a "real" one such as
/// U+29C9: that resolves only through Apple Symbols, which does not exist on
/// the Windows and Debian builds this fork also releases, and a tofu box in
/// place of a control is worse than an unusual codepoint.
const SIDEBAR_COPY_GLYPH: &str = "\u{f0c5}";
/// `nf-fa-wrench`, for the sidebar button that shows or hides the agent
/// toolbelt. From the bundled Symbols Nerd Font for the same reason as
/// [`SIDEBAR_COPY_GLYPH`].
const SIDEBAR_TOOLBELT_GLYPH: &str = "\u{f0ad}";
/// `nf-fa-folder`, for the Worktree toggle in the sidebar footer. From the
/// bundled Symbols Nerd Font for the same reason as [`SIDEBAR_COPY_GLYPH`].
const SIDEBAR_WORKTREE_GLYPH: &str = "\u{f07b}";
/// `nf-fa-lock`, for the sidebar's Secure Keyboard Entry button (macOS). The
/// same glyph upstream draws as the cursor at a password prompt, so the two
/// read as one feature.
const SIDEBAR_SECURE_INPUT_GLYPH: &str = "\u{f023}";
/// `nf-oct-diff`, for the Changes toggle in the sidebar footer: a document
/// with a plus over a minus reads as "changes" where a bare `±` read as maths.
/// From the bundled Symbols Nerd Font for the same reason as
/// [`SIDEBAR_COPY_GLYPH`].
const SIDEBAR_CHANGES_GLYPH: &str = "\u{f440}";
/// `nf-pl-branch`, before the git branch on a tab row's second line.
const SIDEBAR_BRANCH_GLYPH: &str = "\u{e0a0}";
/// `nf-fa-snowflake_o`, from the bundled Symbols Nerd Font: a session whose
/// prompt cache has most likely expired.
const SIDEBAR_COLD_GLYPH: &str = "\u{f2dc}";

/// Gap between the close button's right edge and the right edge of its zone.
/// Both the hover button and the `×` inside it derive from this, and so does the
/// text reserve — see [`sidebar_close_geometry`].
const CLOSE_BUTTON_INSET: f32 = 3.;
const SIDEBAR_SCROLLBAR_GUTTER_W: f32 = 30.;
const SIDEBAR_SCROLLBAR_W: f32 = 10.;
const SIDEBAR_SCROLLBAR_INSET_Y: f32 = 12.;
const RESIZE_GRIP_W: usize = 6;
const AUTO_HIDE_HOVER_SLOP: isize = 0;
const AUTO_HIDE_RETAIN_SLOP: isize = 48;
const AUTO_HIDE_COLLAPSE_DELAY_MS: u64 = 0;
/// How long a WSL agent probe answer is trusted before it is re-asked.
const WSL_AGENT_PROBE_TTL: Duration = Duration::from_secs(300);
/// A WSL agent probe that has not reported back after this long is presumed
/// dead (a bounded `wsl.exe -l --running`, then up to two bounded probes per
/// distro; an unresponsive distro ends after one).
const WSL_AGENT_PROBE_WATCHDOG: Duration = Duration::from_secs(150);
const AUTO_HIDE_RESIZE_GRIP_W: usize = 8;
const MIN_AUTO_HIDE_RAIL_W: usize = 48;
const PANE_TOOLBELT_H: f32 = 32.;
pub(crate) const FLOAT_GAP: f32 = 6.;
const PANE_TOOLBELT_MIN_BUTTON_W: f32 = 88.;
const PANE_TOOLBELT_BUTTON_PAD_X: f32 = 24.;
const PANE_TOOLBELT_DOT_SIZE: f32 = 7.;
const PANE_TOOLBELT_MAX_W: f32 = 760.;
const PANE_TOOLBELT_MIN_W: f32 = 360.;
const PANE_TOOLBELT_RIGHT_INSET: f32 = 44.;
const PANE_COPY_MENU_W: f32 = 360.;
/// Narrower than the copy menu: rows are short agent names, not sentences.
const AGENT_LAUNCH_MENU_W: f32 = 200.;
/// Widest the SSH quick-launch dropdown grows to fit its longest row.
const SSH_MENU_MAX_W: f32 = 520.;
/// Columns the SSH dropdown keeps free past its longest row, so the filter
/// being typed has room before it starts to scroll.
const SSH_MENU_SPARE_COLS: usize = 5;
/// Horizontal space a dropdown row spends around its text: the inset on
/// both sides plus room for the scroll thumb.
const SSH_MENU_TEXT_MARGIN: f32 = 40.;
/// Minimum width of the close-tab context submenu. The labels here
/// ("Close Tabs to the Right", "Close All Other Tabs") are sentences, not
/// one-word commands, so the agent-launch width clips the trailing word.
const CLOSE_TAB_MENU_MIN_W: f32 = 320.;
/// Width of the launch dropdown while the resume submenu is open. Session rows
/// carry a project name, an optional branch and a sentence of description, none
/// of which fits the width a list of agent names needs.
const AGENT_RESUME_MENU_W: f32 = 420.;
/// Ceiling on `agent_ui.launcher.resume_menu_sessions`. The session list is
/// bounded by `resume_menu_max_age_days`; this only stops a pathological
/// transcript directory from turning one menu open into thousands of reads.
const MAX_RESUME_MENU_SESSIONS: u16 = 2000;
/// Sessions the first scan of a window publishes before the full list, so a
/// menu opened for the first time shows rows at once rather than `Scanning…`
/// for as long as a month of transcripts takes to read.
const SESSION_SCAN_FIRST_PAGE: usize = 25;
/// Ceiling on `agent_ui.launcher.restore_last_window_sessions`: every restored
/// session is a new tab and a new agent process.
const MAX_RESTORE_LAST_WINDOW_SESSIONS: u8 = 25;
const PANE_COPY_MENU_ROW_H: f32 = 28.;
const MAX_AGENT_PATTERN_LEN: usize = 256;
const AGENT_PATTERN_REGEX_CACHE_LIMIT: usize = 128;
/// Physical rows read per `get_logical_lines` call when scraping a transcript.
/// Chunking bounds the peak clone and releases the pane's terminal mutex
/// between chunks, so copying a multi-thousand-row scrollback never stalls the
/// pane reader thread inside one long critical section.
pub(crate) const AGENT_TRANSCRIPT_CHUNK_ROWS: isize = 512;
/// Ceiling on the rows one copy action may read, whatever
/// `agent_ui.copy_scrollback_lines` says: `scrollback_lines` accepts values up
/// to 999_999_999 and a mouse click must not try to materialize that.
pub(crate) const AGENT_TRANSCRIPT_MAX_ROWS: usize = 100_000;
/// Prepended when older rows are still in the pane but fell outside the copy
/// window, so a partial copy is never presented as a whole conversation.
pub(crate) const AGENT_TRANSCRIPT_CLIPPED_MARKER: &str = "[… earlier scrollback not included …]";
const WAITING_NOTIFICATION_THROTTLE: Duration = Duration::from_secs(60);
const DEFAULT_AGENT_ADAPTER_IDS: [&str; 8] = [
    "claude",
    "codex",
    "gemini",
    "opencode",
    "copilot",
    "cursor",
    "amp",
    "antigravity",
];

#[derive(Clone, Copy, Debug, PartialEq)]
struct SidebarScrollGeometry {
    track_y: f32,
    track_h: f32,
    thumb_y: f32,
    thumb_h: f32,
    max_offset: usize,
}

impl SidebarScrollGeometry {
    fn new(
        track_y: f32,
        track_h: f32,
        visible: usize,
        total: usize,
        offset: usize,
        min_thumb_h: f32,
    ) -> Option<Self> {
        if total <= visible || visible == 0 || track_h <= 0. {
            return None;
        }

        let max_offset = total.saturating_sub(visible);
        let thumb_h = (track_h * visible as f32 / total as f32)
            .max(min_thumb_h)
            .min(track_h);
        let scroll_range = (track_h - thumb_h).max(0.);
        let thumb_y = if max_offset == 0 {
            track_y
        } else {
            track_y + scroll_range * offset.min(max_offset) as f32 / max_offset as f32
        };

        Some(Self {
            track_y,
            track_h,
            thumb_y,
            thumb_h,
            max_offset,
        })
    }

    fn offset_for_thumb_top(&self, thumb_top: f32) -> Option<usize> {
        if self.max_offset == 0 {
            return None;
        }

        let scroll_range = (self.track_h - self.thumb_h).max(0.);
        if scroll_range <= 0. {
            return None;
        }

        let thumb_top = thumb_top.clamp(self.track_y, self.track_y + scroll_range);
        Some(
            (((thumb_top - self.track_y) / scroll_range) * self.max_offset as f32).round() as usize,
        )
    }
}

/// Most rows a scrollable sidebar dropdown shows at once before it scrolls.
/// The session menus list a month of sessions; a panel as tall as that list
/// would stop being a menu long before it ran off the window.
const DROPDOWN_MAX_VISIBLE_ROWS: usize = 14;
/// Gap between a dropdown's scroll thumb and the menu's right edge.
const DROPDOWN_SCROLLBAR_INSET: f32 = 4.;

/// The slice of a dropdown's rows that is painted while it scrolls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DropdownViewport {
    /// First painted row: the scroll offset, clamped to `max_offset`.
    first: usize,
    /// One past the last painted row.
    end: usize,
    /// Largest offset that still fills the viewport; scrolling stops here.
    max_offset: usize,
}

/// Fit dropdown rows of the given heights into `max_body` pixels, starting at
/// `offset`. `None` when every row fits and nothing needs to scroll.
///
/// Heights are per row (a row carrying a divider is taller), so the page size
/// is not a constant: `max_offset` is the first row from which the remainder
/// fits, not `len - rows_per_page`.
fn dropdown_viewport(heights: &[f32], offset: usize, max_body: f32) -> Option<DropdownViewport> {
    let total: f32 = heights.iter().sum();
    if heights.is_empty() || total <= max_body {
        return None;
    }

    let mut tail = 0.;
    let mut max_offset = heights.len();
    for (index, height) in heights.iter().enumerate().rev() {
        if tail + height > max_body {
            break;
        }
        tail += height;
        max_offset = index;
    }
    // A single row taller than the viewport still has to be reachable.
    let max_offset = max_offset.min(heights.len() - 1);

    let first = offset.min(max_offset);
    let mut used = 0.;
    let mut end = first;
    for height in &heights[first..] {
        if end > first && used + height > max_body {
            break;
        }
        used += height;
        end += 1;
    }
    Some(DropdownViewport {
        first,
        end,
        max_offset,
    })
}

/// Whether a session row's label matches what was typed into the sessions
/// search: every word of the query appears somewhere in the label, in any
/// order and case. An empty query matches everything.
pub(crate) fn session_label_matches(label: &str, query: &str) -> bool {
    let label = label.to_lowercase();
    query
        .split_whitespace()
        .all(|word| label.contains(&word.to_lowercase()))
}

/// Keeps a dropdown's top edge where its first paint put it.
///
/// The sessions menu opens with two rows and grows when the background scan
/// lands. Placed afresh every frame, the taller panel stopped fitting below its
/// button and flipped above it, so the row the user was reaching for slid away
/// and an older session took its place under the pointer.
#[derive(Clone, Copy, Debug)]
pub(crate) struct DropdownPin {
    /// Top edge from an earlier paint; `None` on the first.
    top: Option<f32>,
    /// Rows the menu is expected to grow to. Only the first paint reads it, to
    /// pick the side the full menu fits on.
    expected_rows: usize,
}

/// Top edge of a `menu_h` tall dropdown anchored at `anchor_y`: opens toward
/// `downward`, flips to the other side when that would run off the window, and
/// is clamped inside it either way.
fn dropdown_top(anchor_y: f32, menu_h: f32, downward: bool, window_h: f32) -> f32 {
    let max_y = (window_h - menu_h - FLOAT_GAP).max(FLOAT_GAP);
    if downward {
        let down_y = anchor_y + FLOAT_GAP;
        if down_y + menu_h > window_h - FLOAT_GAP {
            (anchor_y - menu_h - FLOAT_GAP).clamp(FLOAT_GAP, max_y)
        } else {
            down_y.clamp(FLOAT_GAP, max_y)
        }
    } else {
        let up_y = anchor_y - menu_h - FLOAT_GAP;
        if up_y < FLOAT_GAP {
            (anchor_y + FLOAT_GAP).clamp(FLOAT_GAP, max_y)
        } else {
            up_y.clamp(FLOAT_GAP, max_y)
        }
    }
}

/// Scroll geometry of the open session dropdown as last painted, so the wheel,
/// track and thumb handlers act on what the user actually sees.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SidebarDropdownScroll {
    geometry: SidebarScrollGeometry,
    /// Rows one page-click moves by.
    page_rows: usize,
}

lazy_static::lazy_static! {
    static ref BUILT_IN_AGENT_ADAPTERS: config::AgentAdaptersConfig = default_agent_adapters();
    static ref AGENT_PATTERN_REGEX_CACHE: Mutex<HashMap<String, Option<regex::Regex>>> =
        Mutex::new(HashMap::new());
}

pub(crate) fn lerp_rgba(a: LinearRgba, b: LinearRgba, t: f32) -> LinearRgba {
    LinearRgba(
        a.0 + (b.0 - a.0) * t,
        a.1 + (b.1 - a.1) * t,
        a.2 + (b.2 - a.2) * t,
        a.3,
    )
}

/// The two rotating stops of the agent ring plus the hairline it settles into,
/// resolved from `agent_ui.ring_colors` and `agent_ui.animations.colors`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct RingColors {
    /// Warm end of the pair.
    a: LinearRgba,
    /// Cool end of the pair.
    b: LinearRgba,
    /// Settled/resolved hairline: `b` at 55% brightness.
    done: LinearRgba,
    /// Standing outline on a row whose agent is blocked on the user.
    waiting: LinearRgba,
    /// Colour a working status dot breathes in.
    pulse: LinearRgba,
}

impl RingColors {
    /// Preset stops with `agent_ui.animations.colors` layered over them.
    ///
    /// An unset `resolve` stays *derived*: 55% of whatever the cool end ended
    /// up being, in sRGB bytes, so overriding `ring_b` alone moves the settled
    /// hairline with it instead of leaving it on the old preset's hue — and so
    /// an untouched config lands on exactly `preset.settled_stop()`.
    fn resolve(preset: AgentRingColors, overrides: &AgentAnimationColors) -> Self {
        let ((ar, ag, ab), (br, bg, bb)) = preset.stops();
        let (br, bg, bb) = match overrides.ring_b {
            Some(color) => {
                let (r, g, b, _) = color.to_srgb_u8();
                (r, g, b)
            }
            None => (br, bg, bb),
        };
        let a = match overrides.ring_a {
            Some(color) => color.to_linear(),
            None => srgb8_to_linear(ar, ag, ab),
        };
        Self {
            a,
            b: srgb8_to_linear(br, bg, bb),
            done: match overrides.resolve {
                Some(color) => color.to_linear(),
                None => srgb8_to_linear(dim_srgb(br), dim_srgb(bg), dim_srgb(bb)),
            },
            waiting: overrides
                .waiting_glow
                .map(|color| color.to_linear())
                .unwrap_or(a),
            pulse: overrides
                .dot_pulse
                .map(|color| color.to_linear())
                .unwrap_or(a),
        }
    }
}

/// Which sidebar animations may run, resolved from `agent_ui`.
///
/// Kept as a plain value rather than a set of `TermWindow` predicates so the
/// whole gating surface — including the `pulse_working_dot` back-compat rule —
/// can be tested without a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SidebarAnimationGates {
    working_ring: bool,
    resolve_ripple: bool,
    waiting_glow: bool,
    /// The waiting ring's breathing: the moving half of `waiting_glow`.
    waiting_breathe: bool,
    agent_enter: bool,
    rail_breathe: bool,
    dot_pulse: bool,
    /// Chrome nudges, such as the customize-mode Done pulse. Not a
    /// user-facing switch of its own: it follows the master switch and
    /// reduce-motion, and falls back to a steady mark when off.
    nudge: bool,
    /// Keep asking for frames while the window is unfocused.
    unfocused: bool,
}

impl SidebarAnimationGates {
    /// `reduce_motion` is the system's setting; it holds everything still
    /// unless `follow_reduce_motion` is off.
    fn from_config(agent_ui: &AgentUiConfig, reduce_motion: bool) -> Self {
        let anim = agent_ui.resolved_animations();
        let reduced = anim.follow_reduce_motion && reduce_motion;
        let master = anim.enabled && !agent_ui.legacy_animation_kill_switch() && !reduced;
        Self {
            working_ring: master && anim.working_ring,
            resolve_ripple: master && anim.resolve_ripple,
            // Not under `master`: the glow is static state, drawn with no phase
            // and no scheduled frame, and it is the only mark left saying which
            // agent is still blocked on the user.
            waiting_glow: anim.waiting_glow,
            waiting_breathe: master && anim.waiting_glow,
            agent_enter: master && anim.agent_enter,
            rail_breathe: master && anim.rail_breathe,
            dot_pulse: master && anim.dot_pulse && agent_ui.pulse_working_dot,
            nudge: master,
            unfocused: master && anim.unfocused,
        }
    }

    /// Whether anything on this sidebar moves. The waiting glow is excluded
    /// deliberately — it never asks for a frame.
    fn any_motion(&self) -> bool {
        self.working_ring
            || self.resolve_ripple
            || self.waiting_breathe
            || self.agent_enter
            || self.rail_breathe
            || self.dot_pulse
    }
}

/// The system's reduce-motion setting, asked at most once a second: it is a
/// message to the window system, and the gates are resolved many times a
/// frame. A change shows from the next paint after the second is up.
fn system_reduce_motion() -> bool {
    use std::cell::Cell;
    use window::ConnectionOps;
    thread_local! {
        static ASKED: Cell<Option<(Instant, bool)>> = const { Cell::new(None) };
    }
    ASKED.with(|asked| {
        let now = Instant::now();
        if let Some((at, value)) = asked.get() {
            if now.duration_since(at) < Duration::from_secs(1) {
                return value;
            }
        }
        let value = window::Connection::get().is_some_and(|conn| conn.reduce_motion());
        asked.set(Some((now, value)));
        value
    })
}

/// Which of the three mutually exclusive ring treatments a tab row draws.
///
/// Two treatments on one row read as a rendering fault, so the choice is made
/// once, here, rather than by the order of the paint calls.
#[derive(Clone, Copy, Debug, PartialEq)]
enum AgentRowRing {
    None,
    Spin(f32),
    Waiting,
    Resolve(Option<f32>),
}

/// The sidebar's own colour scheme.
///
/// Kept separate from [`TabBarColors`] deliberately. That struct backs the
/// upstream `tab_bar_colors` key and still drives the classic and fancy top tab
/// bars, so neither its defaults nor its field meanings may change here. When
/// the user (or a colour scheme) has actually set `tab_bar_colors` the sidebar
/// keeps deriving from it exactly as it did before; only the unconfigured case
/// picks up the fork's near-black scheme.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SidebarPalette {
    pub(crate) surface: LinearRgba,
    pub(crate) row_fill: LinearRgba,
    pub(crate) row_border: LinearRgba,
    pub(crate) active_fill: LinearRgba,
    pub(crate) hover_fill: LinearRgba,
    pub(crate) pressed_fill: LinearRgba,
    search_fill: LinearRgba,
    focused_search_fill: LinearRgba,
    pub(crate) divider: LinearRgba,
    pub(crate) menu_border: LinearRgba,
    pub(crate) text_active: LinearRgba,
    pub(crate) text_idle: LinearRgba,
    pub(crate) text_meta: LinearRgba,
    /// Fill behind a row whose agent is working, one shade under `row_fill` so
    /// the throbber ring has something to sit on.
    working_fill: LinearRgba,
    /// Colour of every "this agent needs you" mark: the herd status dot, its
    /// pip, the keyboard-selection accent bar and the attention detail line.
    ///
    /// Palette-sourced rather than read straight from
    /// [`agent_herd::ATTENTION_RGB`] so a branded theme can speak its own
    /// attention colour without four literals drifting apart.
    attention: LinearRgba,
    /// The ring around whatever has keyboard focus: a soft lavender, apart
    /// from the accent (running, New Tab) and the attention amber, and never
    /// white, so it shows on any button without glaring in a dark room.
    pub(crate) focus_ring: LinearRgba,
    ring: RingColors,
}

impl SidebarPalette {
    /// Lays `sidebar_colors` over the theme's colours; unset keys keep them.
    fn apply_user_colors(&mut self, user: &config::SidebarColorsConfig) {
        let set = |slot: &mut LinearRgba, color: Option<config::RgbaColor>| {
            if let Some(color) = color {
                *slot = color.to_linear();
            }
        };
        set(&mut self.surface, user.background);
        set(&mut self.row_fill, user.row);
        set(&mut self.active_fill, user.row_active);
        set(&mut self.hover_fill, user.row_hover);
        set(&mut self.pressed_fill, user.row_pressed);
        set(&mut self.working_fill, user.row_working);
        set(&mut self.search_fill, user.field);
        // Buttons are outlined in their resting fill (see `sidebar_palette`).
        set(&mut self.row_border, user.field);
        set(&mut self.focused_search_fill, user.field_focused);
        set(&mut self.divider, user.divider);
        set(&mut self.menu_border, user.menu_border);
        set(&mut self.text_active, user.text);
        set(&mut self.text_idle, user.text_idle);
        set(&mut self.text_meta, user.text_meta);
        set(&mut self.attention, user.attention);
        set(&mut self.focus_ring, user.focus_ring);
    }

    /// The accent the active rail is drawn in: midway between the ring's
    /// two stops.
    pub(crate) fn accent(&self) -> LinearRgba {
        // One accent everywhere: the ring's cool colour, the one a running
        // tab's ring turns in. A blend of both ring colours read as a third,
        // unrelated colour.
        self.ring.b
    }

    /// Fill of a quota bar: the accent while there is room, turning to the
    /// attention colour as the window runs out.
    pub(crate) fn gauge_color(&self, level: crate::agent_herd::quota::GaugeLevel) -> LinearRgba {
        use crate::agent_herd::quota::GaugeLevel;
        match level {
            GaugeLevel::Ok => self.accent(),
            GaugeLevel::Warn => lerp_rgba(self.accent(), self.attention, 0.55),
            GaugeLevel::Critical => self.attention,
        }
    }

    fn modern(ring: RingColors) -> Self {
        Self {
            ring,
            surface: srgb8_to_linear(0x0c, 0x0c, 0x0e),
            row_fill: srgb8_to_linear(0x14, 0x14, 0x17),
            row_border: srgb8_to_linear(0x21, 0x21, 0x27),
            active_fill: srgb8_to_linear(0x1c, 0x1c, 0x21),
            hover_fill: srgb8_to_linear(0x17, 0x17, 0x1a),
            pressed_fill: srgb8_to_linear(0x22, 0x22, 0x2a),
            search_fill: srgb8_to_linear(0x14, 0x14, 0x17),
            focused_search_fill: srgb8_to_linear(0x1c, 0x1c, 0x21),
            divider: srgb8_to_linear(0x1a, 0x1a, 0x1f),
            menu_border: srgb8_to_linear(0x26, 0x26, 0x2e),
            text_active: srgb8_to_linear(0xe8, 0xe8, 0xee),
            text_idle: srgb8_to_linear(0x8a, 0x8a, 0x94),
            text_meta: srgb8_to_linear(0x5a, 0x5a, 0x63),
            working_fill: srgb8_to_linear(0x13, 0x13, 0x17),
            attention: default_attention(),
            focus_ring: default_focus_ring(),
        }
    }

    /// The chrome of whatever brand this build was compiled with
    /// (`BRAND_ACCENT` / `BRAND_ATTENTION` / `BRAND_NEUTRAL`, see
    /// `config::brand`).
    ///
    /// Brand *accents* on a dark neutral base, not a wash of brand colour:
    /// surfaces are near-black tinted a few percent toward the brand neutral, the
    /// accent appears only where the UI means *active / focused*, and the
    /// attention colour is reserved for "this agent needs you". That keeps a
    /// sidebar full of idle rows readable and leaves the brand colours meaning
    /// something when they do show up.
    fn brand(ring: RingColors) -> Self {
        let accent = srgb8_to_linear_tuple(brand::accent());
        let grey = srgb8_to_linear_tuple(brand::neutral());
        let base = srgb8_to_linear(0x0a, 0x0a, 0x0b);
        // Near-black, warmed toward the brand neutral so the chrome reads as the
        // brand's own grey rather than blue-black.
        let surface = lerp_rgba(base, grey, 0.06);
        let row_fill = lerp_rgba(base, grey, 0.13);
        Self {
            surface,
            row_fill,
            row_border: lerp_rgba(lerp_rgba(base, grey, 0.24), accent, 0.10),
            active_fill: lerp_rgba(row_fill, accent, 0.14),
            hover_fill: lerp_rgba(base, grey, 0.17),
            pressed_fill: lerp_rgba(row_fill, accent, 0.22),
            search_fill: row_fill,
            focused_search_fill: lerp_rgba(row_fill, accent, 0.12),
            divider: lerp_rgba(base, grey, 0.20),
            menu_border: lerp_rgba(lerp_rgba(base, grey, 0.28), accent, 0.10),
            text_active: srgb8_to_linear(0xe9, 0xea, 0xec),
            // Brand neutral lifted until it clears body-text contrast; the
            // unlifted neutral stays exact on `text_meta`, where it belongs.
            text_idle: lerp_rgba(grey, srgb8_to_linear(0xff, 0xff, 0xff), 0.32),
            text_meta: grey,
            working_fill: lerp_rgba(base, grey, 0.10),
            // An unbranded build keeps the stock amber, so `sidebar_theme =
            // "Brand"` is coherent even with no palette compiled in.
            attention: match brand::ATTENTION {
                Some(c) => srgb8_to_linear_tuple(c),
                None => default_attention(),
            },
            focus_ring: default_focus_ring(),
            ring,
        }
    }

    fn from_tab_bar(colors: &TabBarColors, ring: RingColors) -> Self {
        let surface = opaque(colors.background().to_linear());
        let text_active = colors.active_tab().fg_color.to_linear();
        let text_idle = colors.inactive_tab().fg_color.to_linear();
        let row_fill = opaque(colors.inactive_tab().bg_color.to_linear());
        Self {
            surface,
            row_fill,
            row_border: lerp_rgba(surface, text_idle, 0.12),
            active_fill: lerp_rgba(surface, text_idle, 0.18),
            hover_fill: lerp_rgba(surface, text_idle, 0.10),
            pressed_fill: lerp_rgba(surface, text_idle, 0.15),
            search_fill: lerp_rgba(surface, text_idle, 0.07),
            focused_search_fill: lerp_rgba(surface, text_idle, 0.13),
            divider: colors.inactive_tab().bg_color.to_linear().mul_alpha(0.8),
            menu_border: lerp_rgba(row_fill, text_active, 0.12),
            text_active,
            text_idle,
            text_meta: text_idle.mul_alpha(0.60),
            working_fill: row_fill,
            attention: default_attention(),
            focus_ring: default_focus_ring(),
            ring,
        }
    }

    /// Derive the whole palette from just the window's background and
    /// foreground, for the common case where the user themed `colors.background`
    /// and `colors.foreground` but never set `tab_bar`.
    ///
    /// The surface is lifted one step *toward* the foreground so the sidebar
    /// reads as raised chrome against the recessed terminal well, matching the
    /// convention editors use for their side panels. Everything else is a lerp
    /// from that surface toward the foreground, so the same ratios invert
    /// correctly under a light colour scheme: lerping a white background toward
    /// a dark foreground darkens the sidebar, preserving the contrast direction
    /// rather than flipping it.
    fn from_window_colors(bg: LinearRgba, fg: LinearRgba, ring: RingColors) -> Self {
        let surface = opaque(lerp_rgba(bg, fg, 0.05));
        Self {
            surface,
            row_fill: lerp_rgba(surface, fg, 0.05),
            row_border: lerp_rgba(surface, fg, 0.14),
            active_fill: lerp_rgba(surface, fg, 0.13),
            hover_fill: lerp_rgba(surface, fg, 0.09),
            pressed_fill: lerp_rgba(surface, fg, 0.17),
            search_fill: lerp_rgba(surface, fg, 0.05),
            focused_search_fill: lerp_rgba(surface, fg, 0.13),
            // Stronger than the other borders on purpose: this is the only
            // thing separating the sidebar from the terminal beside it.
            divider: lerp_rgba(surface, fg, 0.22),
            menu_border: lerp_rgba(surface, fg, 0.18),
            text_active: fg,
            text_idle: lerp_rgba(surface, fg, 0.68),
            text_meta: lerp_rgba(surface, fg, 0.42),
            working_fill: lerp_rgba(surface, fg, 0.04),
            attention: default_attention(),
            focus_ring: default_focus_ring(),
            ring,
        }
    }
}

/// How long a window waits before writing its agent-session snapshot again.
///
/// The set is checked every paint but changes rarely; this bounds a burst of
/// tab churn to one write rather than one per frame.
const SNAPSHOT_WRITE_INTERVAL: Duration = Duration::from_secs(2);

/// Repaint cadence while a status dot is pulsing. ~30fps is ample for a 1.6s
/// breath and half the cost of the 16ms drop-flash interval.
const AGENT_PULSE_FRAME_INTERVAL: Duration = Duration::from_millis(33);

/// Reference instant for the agent status pulse.
///
/// Process-global rather than per-window (`TermWindow::created`): a window
/// opened later would otherwise breathe out of step with the first one, and the
/// point of the pulse is that every working agent reads as working at the same
/// moment. Deliberately unseeded per item, unlike the tab bar's
/// `spinner_phase`, which exists to spread tabs apart.
static AGENT_PULSE_EPOCH: LazyLock<Instant> = LazyLock::new(Instant::now);

/// One turn of a running tab's ring.
const TAB_RING_TURN_SECS: f32 = 1.1;

/// Time per sprite step of a turning ring: one turn is
/// [`RING_TURN_STEPS`](crate::termwindow::tgz_ui_text::RING_TURN_STEPS)
/// sprites.
fn ring_step_interval() -> Duration {
    Duration::from_secs_f32(
        TAB_RING_TURN_SECS / crate::termwindow::tgz_ui_text::RING_TURN_STEPS as f32,
    )
}

/// Where a turning ring is, `0.0..1.0`, as a whole number of sprite steps.
///
/// Floor, not round, of elapsed time over the step: a frame that lands just
/// after a step boundary shows exactly that step, so every ring moves one
/// sprite per step, evenly. Rings used to be timed off the pulse grid
/// (33 ms), which a ring step (1.1 s / 48 ≈ 22.9 ms) does not divide: each
/// frame moved 1.44 steps, rounded to alternating jumps of one and two
/// sprites, and the ring visibly stuttered.
fn ring_turn_phase(elapsed: Duration) -> f32 {
    let steps = crate::termwindow::tgz_ui_text::RING_TURN_STEPS as u128;
    let step = elapsed.as_nanos() / ring_step_interval().as_nanos().max(1);
    (step % steps) as f32 / steps as f32
}

/// The next ring step boundary after now, on the grid measured from
/// [`AGENT_PULSE_EPOCH`], so every ring in every window steps together.
fn next_ring_step_due() -> Instant {
    let interval = ring_step_interval().as_nanos().max(1);
    let elapsed = AGENT_PULSE_EPOCH.elapsed().as_nanos();
    *AGENT_PULSE_EPOCH + Duration::from_nanos(((elapsed / interval + 1) * interval) as u64)
}

/// Instant at which the pulse next needs a frame, snapped to the frame grid
/// measured from [`AGENT_PULSE_EPOCH`].
///
/// Snapping matters: `now + interval` drifts by however long the repaint took,
/// so several dots asking on different frames would slowly spread apart. On a
/// grid boundary every caller within one frame gets the same answer.
fn next_agent_pulse_frame_due() -> Instant {
    let interval = AGENT_PULSE_FRAME_INTERVAL.as_nanos();
    let elapsed = AGENT_PULSE_EPOCH.elapsed().as_nanos();
    let next_frame = elapsed / interval + 1;
    *AGENT_PULSE_EPOCH + Duration::from_nanos((next_frame * interval) as u64)
}

/// Slow pulse in `0.0..=1.0`, smoothstep-eased.
///
/// Derived from wall clock so every dot breathes in phase with no per-dot
/// state. Smoothstep over a triangle wave is continuous in value and first
/// derivative at the turnaround, so the dot breathes instead of ticking.
fn agent_pulse_phase(elapsed: Duration, period: Duration) -> f32 {
    let period_ms = period.as_millis() as f32;
    if period_ms <= 1. {
        return 0.;
    }
    let t = (elapsed.as_millis() as f32 % period_ms) / period_ms;
    let triangle = 1. - (2. * t - 1.).abs();
    triangle * triangle * (3. - 2. * triangle)
}

/// Idle time in footer customize mode before Done first pulses, and the
/// spacing of the pulses after that.
const FOOTER_EDIT_NUDGE_EVERY: Duration = Duration::from_secs(10);
/// How long one Done pulse lasts.
const FOOTER_EDIT_NUDGE_LEN: Duration = Duration::from_millis(1200);
/// Done's accent level while motion is held still: a steady mark instead of a
/// pulse, so a forgotten customize mode still stands out.
const FOOTER_EDIT_NUDGE_STILL: f32 = 0.6;

/// When the footer nudge next needs a frame.
#[derive(Debug, Clone, Copy, PartialEq)]
enum NudgeWake {
    /// One frame after this much time: the next pulse starts then.
    After(Duration),
    /// Every frame on the pulse grid: a pulse is running.
    NextFrame,
    /// Nothing changes until the user does something.
    Never,
}

/// How strongly Done is marked after `idle` in customize mode, `0.0..=1.0`,
/// and when that next changes. A pulse every [`FOOTER_EDIT_NUDGE_EVERY`] once
/// the user has been idle that long; with `animate` off, a steady
/// [`FOOTER_EDIT_NUDGE_STILL`] from then on instead.
fn footer_edit_nudge(idle: Duration, animate: bool) -> (f32, NudgeWake) {
    if idle < FOOTER_EDIT_NUDGE_EVERY {
        return (0., NudgeWake::After(FOOTER_EDIT_NUDGE_EVERY - idle));
    }
    if !animate {
        return (FOOTER_EDIT_NUDGE_STILL, NudgeWake::Never);
    }
    let every = FOOTER_EDIT_NUDGE_EVERY.as_nanos();
    let into = Duration::from_nanos(((idle - FOOTER_EDIT_NUDGE_EVERY).as_nanos() % every) as u64);
    if into < FOOTER_EDIT_NUDGE_LEN {
        let t = into.as_secs_f32() / FOOTER_EDIT_NUDGE_LEN.as_secs_f32();
        ((std::f32::consts::PI * t).sin(), NudgeWake::NextFrame)
    } else {
        (0., NudgeWake::After(FOOTER_EDIT_NUDGE_EVERY - into))
    }
}

/// One full turn of the working-agent throbber ring.
const THROBBER_SPIN: Duration = Duration::from_millis(9000);
/// Period of the active tab rail's opacity breathe.
const RAIL_BREATHE_PERIOD: Duration = Duration::from_millis(6000);
/// Dimmest point of that breathe.
const RAIL_BREATHE_FLOOR: f32 = 0.85;
/// Vertical bands the rail's two-colour ramp is quantised into. The renderer
/// has no gradient primitive, so the ramp is a stack of adjacent flat quads;
/// at 3px wide and ~24px tall the banding is not resolvable.
const RAIL_GRADIENT_BANDS: usize = 5;

/// Quota bars in the usage popup: gap between label, bar and caption (logical
/// px, × DPI), bar height as a share of the cell height, and how far the
/// empty track is mixed from the row fill towards the text colour.
const USAGE_GAUGE_GAP: f32 = 8.;
/// Room between two value columns of the usage popup (logical px, × DPI).
const USAGE_CELL_GAP: f32 = 12.;
const USAGE_GAUGE_HEIGHT_RATIO: f32 = 0.42;
const USAGE_GAUGE_TRACK_MIX: f32 = 0.16;
/// The usage popup's bar graphs: the one-line graph's height as a share of
/// the cell height, the gap between its bars and between the expanded
/// chart's (logical px, × DPI), how far gridlines and idle buttons are mixed
/// from the popup fill towards the text colour, and how far the selected
/// span button is mixed towards the accent. The span mix stays low (the mix
/// is linear, so 0.35 already lands mid-tone) so the label keeps the light
/// text colour: at mid-tone neither light text nor dark ink reads.
const USAGE_BARS_HEIGHT_RATIO: f32 = 0.8;
const USAGE_BAR_GAP: f32 = 2.;
const USAGE_CHART_BAR_GAP: f32 = 6.;
/// Share of a day's column the gap beside its chart bar takes.
const USAGE_CHART_GAP_SHARE: f32 = 0.4;
const USAGE_CHART_GRID_MIX: f32 = 0.08;
const USAGE_TAB_ACTIVE_MIX: f32 = 0.18;
/// Height of the meter along the `Σ` button's foot (logical px, × DPI).
const USAGE_BUTTON_METER_H: f32 = 3.;
/// Tile pitch along the ring, as a fraction of the stroke.
///
/// The ring is a gradient drawn as flat tiles, so this is the difference
/// between reading as a gradient and reading as bars: a fixed handful of
/// segments per edge left ~48px of one flat colour on a full-width row. Below
/// 1.0 the tiles overlap, which also closes the seams between them.
const THROBBER_TILE_PITCH: f32 = 0.6;
/// Outlines at or below this perimeter sample the ramp at a sub-pixel pitch.
///
/// The collapsed rail's icon tile wraps the same conic gradient into ~90px of
/// outline where a full-width row gives it ~600px, so at the straight-edge
/// pitch the whole ramp crosses in a few dozen tiles and bands into visible
/// steps — the "low-res" look. Halving the pitch there doubles the ramp's
/// colour steps; the straight spans of a big row keep the cheap pitch.
const THROBBER_FINE_PITCH_MAX_PERIMETER: f32 = 220.;
/// Pitch floor on those small outlines. Overlapping tiles already close the
/// seams, so going below half a pixel buys nothing but quad count.
const THROBBER_FINE_PITCH_FLOOR: f32 = 0.5;
const DONE_RING_IN_MS: u64 = 260;
const DONE_RING_OUT_MS: u64 = 1100;
/// How far the resolve ring expands past the row as it fades out.
/// How far the finished ring swells past the row as it departs. Small values
/// read as the border thickening rather than as a ripple leaving.
const DONE_RING_GROW_PX: f32 = 6.;
/// What the finished row keeps once the pulse is gone. Enough to mark it as
/// resolved, faint enough not to compete with the active row's own outline.
const DONE_RING_SETTLED_STRENGTH: f32 = 0.2;
/// How strongly a row whose agent is blocked on the user is outlined. Well
/// above [`DONE_RING_SETTLED_STRENGTH`], because this one has to be findable at
/// a glance in a list of finished rows — it is the only thing left saying which
/// agent still needs you.
const WAITING_GLOW_STRENGTH: f32 = 0.8;
/// A new agent's row slides in over this long. Short enough not to delay the
/// list, long enough to be seen as movement rather than a jump.
const AGENT_ENTER_MS: u64 = 340;
const AGENT_ENTER_SLIDE_PX: f32 = 12.;

/// Copy → checkmark → copy, all measured from the click. The check draws
/// itself in over `DRAW` while the copy icon fades out over `ICON_OUT`, stays
/// until `HOLD`, then the two crossfade back over `FADE`.
const COPY_CHECK_DRAW_MS: u64 = 220;
const COPY_CHECK_ICON_OUT_MS: u64 = 120;
const COPY_CHECK_HOLD_MS: u64 = 1000;
const COPY_CHECK_FADE_MS: u64 = 180;
/// The check's path in a unit box: down to the elbow, then up to the right.
/// The short leg is a third of the length, so it is drawn first and quickly.
const COPY_CHECK_PATH: [(f32, f32); 3] = [(0.18, 0.54), (0.42, 0.76), (0.82, 0.28)];
/// Stroke width as a share of the check's box, and its floor in px.
const COPY_CHECK_STROKE_RATIO: f32 = 0.11;
const COPY_CHECK_STROKE_MIN_PX: f32 = 1.5;

/// One frame of the copy checkmark.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CopyCheckFrame {
    /// How much of the check's stroke is drawn, `0.0..=1.0`.
    pub draw: f32,
    /// Opacity of the check.
    pub check_alpha: f32,
    /// Opacity of the control's normal face (copy glyph or "Copy" label).
    pub icon_alpha: f32,
}

/// Where the copy animation is `elapsed` after the click; `None` once it is
/// over and the control paints its normal face.
///
/// Pure function of time, like the agent pulse, so it needs no per-frame
/// mutable state and is unit-testable.
pub(crate) fn copy_check_frame(elapsed: Duration) -> Option<CopyCheckFrame> {
    let ms = elapsed.as_secs_f32() * 1000.;
    let hold = COPY_CHECK_HOLD_MS as f32;
    let fade = COPY_CHECK_FADE_MS as f32;
    if ms >= hold + fade {
        return None;
    }
    let draw_t = (ms / COPY_CHECK_DRAW_MS as f32).clamp(0., 1.);
    // Ease-out cubic: the stroke flicks in and settles.
    let draw = 1. - (1. - draw_t).powi(3);
    let (check_alpha, icon_alpha) = if ms < hold {
        let out = (ms / COPY_CHECK_ICON_OUT_MS as f32).clamp(0., 1.);
        (1., 1. - out)
    } else {
        let back = ((ms - hold) / fade).clamp(0., 1.);
        (1. - back, back)
    };
    Some(CopyCheckFrame {
        draw,
        check_alpha,
        icon_alpha,
    })
}

/// Centres of the tiles that draw the first `progress` of the check, in px
/// from the top-left of a `side`-sized box.
///
/// The renderer has no line primitive and `poly_quad` takes only static
/// shapes, so a partial stroke is stamped from overlapping squares, the way
/// the throbber ring is.
pub(crate) fn check_stroke_points(progress: f32, side: f32, stroke: f32) -> Vec<(f32, f32)> {
    let progress = progress.clamp(0., 1.);
    if progress <= 0. || side <= 0. {
        return Vec::new();
    }
    let path: Vec<(f32, f32)> = COPY_CHECK_PATH
        .iter()
        .map(|(x, y)| (x * side, y * side))
        .collect();
    let lengths: Vec<f32> = path
        .windows(2)
        .map(|w| ((w[1].0 - w[0].0).powi(2) + (w[1].1 - w[0].1).powi(2)).sqrt())
        .collect();
    let total: f32 = lengths.iter().sum();
    let target = total * progress;
    let pitch = (stroke * THROBBER_TILE_PITCH).max(0.5);
    let mut points = Vec::new();
    let mut walked = 0.;
    for (w, len) in path.windows(2).zip(&lengths) {
        if walked >= target || *len <= 0. {
            break;
        }
        let along = (target - walked).min(*len);
        let mut d = 0.;
        while d < along {
            let t = d / len;
            points.push((
                w[0].0 + (w[1].0 - w[0].0) * t,
                w[0].1 + (w[1].1 - w[0].1) * t,
            ));
            d += pitch;
        }
        // Always land exactly on the stroke's current end.
        let t = along / len;
        points.push((
            w[0].0 + (w[1].0 - w[0].0) * t,
            w[0].1 + (w[1].1 - w[0].1) * t,
        ));
        walked += len;
    }
    points
}

/// Linear `0.0..1.0` sawtooth.
///
/// The throbber rotates at a constant rate — the mockup's `linear` spin — so it
/// cannot reuse the smoothstep triangle the status dot breathes on. Same shared
/// epoch though, so every working row points the same way at the same instant.
fn spin_phase(elapsed: Duration, period: Duration) -> f32 {
    let period_ms = period.as_millis() as f32;
    if period_ms <= 1. {
        return 0.;
    }
    (elapsed.as_millis() as f32 % period_ms) / period_ms
}

/// Fraction of a full turn, clockwise from 12 o'clock, of the point
/// `(px, py)` seen from `(cx, cy)`.
fn ring_turn_at(cx: f32, cy: f32, px: f32, py: f32) -> f32 {
    let angle = (px - cx).atan2(cy - py);
    (angle / std::f32::consts::TAU).rem_euclid(1.0)
}

/// Colour of the throbber ring at `turn_t`, with the whole ring rotated by
/// `phase` turns.
///
/// Mirrors the mockup's conic-gradient stops: a warm arc across 52°–128°, a
/// cool arc across 232°–308°, and a ramp to nothing on either side of both. The
/// returned alpha is coverage against whatever the caller is drawing over, not
/// something to hand the blender; `None` is a full gap.
fn throbber_ring_color(ring: RingColors, turn_t: f32, phase: f32) -> Option<LinearRgba> {
    let deg = (turn_t - phase).rem_euclid(1.0) * 360.;
    let (color, coverage) = if deg < 52. {
        (ring.a, deg / 52.)
    } else if deg < 128. {
        (ring.a, 1.)
    } else if deg < 180. {
        (ring.a, 1. - (deg - 128.) / 52.)
    } else if deg < 232. {
        (ring.b, (deg - 180.) / 52.)
    } else if deg < 308. {
        (ring.b, 1.)
    } else {
        (ring.b, 1. - (deg - 308.) / 52.)
    };
    (coverage > 0.01).then(|| color.mul_alpha(coverage))
}

/// Colour of one throbber tile, over the continuous under-ring.
///
/// A gap in the ramp still paints, in `under`. Skipping it left a tile's worth
/// of outline undrawn, and since the tiles are a stroke wide but advance by
/// less than that, the miss opened a sub-pixel sliver of the row's own dark
/// interior right where the two arcs hand over.
fn throbber_tile_color(ring: RingColors, under: LinearRgba, turn_t: f32, phase: f32) -> LinearRgba {
    match throbber_ring_color(ring, turn_t, phase) {
        Some(color) => lerp_rgba(under, color, color.3),
        None => under,
    }
}

/// The throbber's tile centres, as one closed outline walked clockwise from the
/// top-left corner, so consecutive points are neighbours on the perimeter.
///
/// Points advance by less than `stroke`, which is the tile's own width, so
/// consecutive tiles overlap and no sliver of the row can show between them.
fn throbber_outline(rect: RectF, radius: f32, stroke: f32) -> Vec<(f32, f32)> {
    let x = rect.min_x();
    let y = rect.min_y();
    let w = rect.size.width;
    let h = rect.size.height;
    // The ring is a gradient sampled as flat tiles, so tile pitch is what
    // decides whether it reads as a gradient or as bars. Advancing by a
    // fraction of the stroke keeps each colour step under a pixel or two
    // and overlaps neighbours, which also hides the seams between them.
    // A small outline gets the finer pitch: with the perimeter shortened,
    // the fixed pitch starves the ramp of tiles and it bands.
    let mid = (radius - stroke * 0.5).max(0.);
    let perimeter = 2. * (w - 2. * radius).max(0.)
        + 2. * (h - 2. * radius).max(0.)
        + 2. * std::f32::consts::PI * mid;
    let advance = if perimeter <= THROBBER_FINE_PITCH_MAX_PERIMETER {
        (stroke * THROBBER_TILE_PITCH).max(THROBBER_FINE_PITCH_FLOOR)
    } else {
        (stroke * THROBBER_TILE_PITCH).max(1.)
    };
    let inset = stroke * 0.5;
    let quarter = std::f32::consts::FRAC_PI_2;
    let corner_steps = if mid > 0. {
        ((mid * quarter) / advance).ceil().max(1.) as usize
    } else {
        0
    };

    let mut outline: Vec<(f32, f32)> = Vec::new();
    let arc = |outline: &mut Vec<(f32, f32)>, ox: f32, oy: f32, start: f32| {
        for i in 0..=corner_steps {
            let theta = start + quarter * (i as f32 / corner_steps.max(1) as f32);
            outline.push((ox + mid * theta.cos(), oy + mid * theta.sin()));
        }
    };
    let span = |outline: &mut Vec<(f32, f32)>, from: f32, to: f32, horiz: bool, fixed: f32| {
        let len = to - from;
        if len.abs() <= f32::EPSILON {
            return;
        }
        let steps = (len.abs() / advance).ceil().max(1.) as usize;
        for i in 0..=steps {
            let p = from + len * (i as f32 / steps as f32);
            outline.push(if horiz { (p, fixed) } else { (fixed, p) });
        }
    };

    arc(&mut outline, x + radius, y + radius, std::f32::consts::PI);
    span(&mut outline, x + radius, x + w - radius, true, y + inset);
    arc(
        &mut outline,
        x + w - radius,
        y + radius,
        1.5 * std::f32::consts::PI,
    );
    span(
        &mut outline,
        y + radius,
        y + h - radius,
        false,
        x + w - inset,
    );
    arc(&mut outline, x + w - radius, y + h - radius, 0.);
    span(
        &mut outline,
        x + w - radius,
        x + radius,
        true,
        y + h - inset,
    );
    arc(&mut outline, x + radius, y + h - radius, quarter);
    span(&mut outline, y + h - radius, y + radius, false, x + inset);
    outline
}

/// Each outline point's position in the sweep, as a fraction of the *arc
/// length* travelled — never the angle to the row's centre.
///
/// On a 264x44 row the angle is violently non-uniform: each long edge covers
/// ~160 degrees while each short edge covers ~20, so a whole short edge shared
/// one colour and blinked on and off as an arc crossed it, a lit blob detaching
/// from the smooth motion on the long edges. Arc length gives every pixel of the
/// outline the same share of the sweep.
///
/// `None` when the outline is degenerate and nothing should be drawn.
fn throbber_outline_turns(outline: &[(f32, f32)]) -> Option<Vec<f32>> {
    if outline.len() < 2 {
        return None;
    }
    let mut travelled = Vec::with_capacity(outline.len());
    let mut total = 0f32;
    let mut previous = *outline.last().unwrap();
    for point in outline {
        total += (point.0 - previous.0).hypot(point.1 - previous.1);
        travelled.push(total);
        previous = *point;
    }
    if total <= 0. {
        return None;
    }
    Some(travelled.into_iter().map(|at| at / total).collect())
}

/// Per-row agent animation, derived entirely from the shared pulse epoch plus
/// two timestamps on the pane's detection cache entry. No row owns an animator.
#[derive(Clone, Copy, Debug)]
struct AgentRowAnimation {
    /// `1.0` once the row has finished sliding in.
    enter: f32,
    /// Throbber rotation while the agent is working.
    spin: Option<f32>,
    /// One-shot resolve ring intensity while it plays.
    resolve: Option<f32>,
    /// The resolve ring has finished; leave the quiet hairline behind.
    settled: bool,
    /// The agent is in the waiting queue: mark the row until the user looks at
    /// it. Not a phase — this glow never animates.
    waiting: bool,
}

impl AgentRowAnimation {
    fn still() -> Self {
        Self {
            enter: 1.,
            spin: None,
            resolve: None,
            settled: false,
            waiting: false,
        }
    }

    fn slide_x(&self) -> f32 {
        -(1. - self.enter) * AGENT_ENTER_SLIDE_PX
    }

    /// The single ring treatment this row draws, in precedence order: the
    /// throbber outranks the standing waiting glow, which outranks the
    /// departing ripple and the hairline it settles into.
    fn ring_treatment(&self) -> AgentRowRing {
        if let Some(phase) = self.spin {
            AgentRowRing::Spin(phase)
        } else if self.waiting {
            AgentRowRing::Waiting
        } else if self.resolve.is_some() || self.settled {
            AgentRowRing::Resolve(self.resolve)
        } else {
            AgentRowRing::None
        }
    }

    /// While the ring is turning it already says everything the dot says,
    /// louder. Drawing both left a static pip inside a moving outline, reading
    /// as a piece that had come off it.
    fn shows_status_dot(&self) -> bool {
        self.spin.is_none()
    }
}

fn agent_is_working(status: &AgentStatus) -> bool {
    matches!(status, AgentStatus::Running | AgentStatus::Streaming)
}

/// Which of a tab's agent panes the tab row speaks for, given
/// `(pane_id, status, is_primary)` in pane order.
///
/// A working agent wins outright, then one waiting for input, then the tab's
/// primary pane, then pane order. The row carries the throbber ring, so
/// preferring the working agent is what keeps a tab whose agent is busy in a
/// background split reading as busy.
fn pick_sidebar_agent_pane(candidates: &[(PaneId, AgentStatus, bool)]) -> Option<PaneId> {
    candidates
        .iter()
        .enumerate()
        .min_by_key(|(index, (_, status, is_primary))| {
            let rank = if agent_is_working(status) {
                0u8
            } else if *status == AgentStatus::WaitingForInput {
                1
            } else if *is_primary {
                2
            } else {
                3
            };
            (rank, !*is_primary, *index)
        })
        .map(|(_, (pane_id, _, _))| *pane_id)
}

fn deflate_rect(rect: RectF, by: f32) -> RectF {
    euclid::rect(
        rect.min_x() + by,
        rect.min_y() + by,
        (rect.size.width - 2. * by).max(0.),
        (rect.size.height - 2. * by).max(0.),
    )
}

/// Accent for an agent status dot.
///
/// `pulse` is `None` when nothing should animate. A phase modulates brightness
/// only, never geometry, so a pulse can never trigger a relayout. Phase 1.0 is
/// exactly the static colour, so enabling the pulse never makes a dot brighter
/// than it was before.
///
/// A *working* dot pulses in `pulse_accent` (the ring's warm end) rather than in
/// `base`: a dot breathing in the vendor's own hue sat right next to the
/// throbber and read as a second, unrelated indicator. Identity is still carried
/// by `base` everywhere the dot is not pulsing, so agents stay distinguishable
/// in the lists. Waiting-for-input keeps its own attention colour, which is the
/// one hue that is supposed to stand apart.
///
/// `waiting_color` is that attention colour, resolved by the caller via
/// `RingColors::waiting` -- the same source `paint_agent_waiting_glow` uses
/// for the row's own glow -- so the dot and the glow never disagree and
/// neither ignores a `sidebar_theme`/`agent_ui.animations.colors.waiting_glow`
/// override. This function stays pure: it takes the resolved colour rather
/// than reaching for config or globals itself.
fn agent_status_dot_accent(
    status: &AgentStatus,
    base: LinearRgba,
    surface: LinearRgba,
    pulse: Option<f32>,
    pulse_accent: LinearRgba,
    waiting_color: LinearRgba,
) -> LinearRgba {
    let color = if *status == AgentStatus::WaitingForInput {
        waiting_color
    } else if pulse.is_some() && agent_is_working(status) {
        pulse_accent
    } else {
        base
    };
    match pulse {
        // Breathe between 55% and 100% of the accent against the surface behind
        // it: enough to read as motion, never dim enough to look disabled.
        Some(phase) => lerp_rgba(surface, color, 0.55 + 0.45 * phase.clamp(0., 1.)),
        None => color,
    }
}

fn opaque(color: LinearRgba) -> LinearRgba {
    LinearRgba(color.0, color.1, color.2, 1.0)
}

fn srgb8_to_linear(r: u8, g: u8, b: u8) -> LinearRgba {
    LinearRgba::with_srgba(r, g, b, 255)
}

/// Same, for the `(u8, u8, u8)` triples the brand and vendor tables store.
fn srgb8_to_linear_tuple((r, g, b): (u8, u8, u8)) -> LinearRgba {
    srgb8_to_linear(r, g, b)
}

/// Attention colour for every theme that does not brand its own: the amber the
/// waiting queue has always used.
/// The keyboard focus ring's default: #A99BD6.
fn default_focus_ring() -> LinearRgba {
    srgb8_to_linear(0xa9, 0x9b, 0xd6)
}

fn default_attention() -> LinearRgba {
    srgb8_to_linear_tuple(crate::agent_herd::ATTENTION_RGB)
}

/// Near-black label colour, for fills no scheme foreground can sit on.
const LABEL_INK: LinearRgba = LinearRgba(0.03, 0.03, 0.035, 1.0);

/// WCAG-style contrast ratio between two relative luminances.
fn contrast_ratio(a: f32, b: f32) -> f32 {
    let (hi, lo) = if a > b { (a, b) } else { (b, a) };
    (hi + 0.05) / (lo + 0.05)
}

/// Label colour for a chip or row whose fill is `bg`.
///
/// `fg` is the palette's own foreground, so these labels follow the configured
/// colour scheme rather than being forced to pure white. It only wins while it
/// is actually the more readable of the two candidates: a fixed luminance
/// threshold used to hand a mid-grey fill (the active rail tile, luminance
/// ~0.41) a near-white scheme foreground, painting the tab glyph light on
/// light and all but erasing it. Comparing both candidates' contrast against
/// the fill has no such blind band — mid-grey now takes the ink.
pub(crate) fn contrast_label_color(bg: LinearRgba, fg: LinearRgba) -> LinearRgba {
    let bg_lum = bg.relative_luminance();
    if contrast_ratio(bg_lum, fg.relative_luminance())
        >= contrast_ratio(bg_lum, LABEL_INK.relative_luminance())
    {
        fg
    } else {
        LABEL_INK
    }
}

fn line_to_string(line: &Line) -> String {
    line.visible_cells()
        .map(|cell| cell.str().to_string())
        .collect::<String>()
}

fn is_agent_user_prompt_line(line: &str) -> bool {
    split_agent_user_prompt_line(line).is_some()
}

fn clean_agent_content_line(line: &str) -> String {
    let trimmed = line.trim_end();
    trimmed
        .strip_prefix("⏺ ")
        .or_else(|| trimmed.strip_prefix("● "))
        .map(str::trim_start)
        .unwrap_or(trimmed)
        .to_string()
}

fn split_agent_user_prompt_line(line: &str) -> Option<&str> {
    let trimmed = line.trim_start();
    for prefix in ["> ", "› ", "❯ "] {
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            return Some(rest.trim_start());
        }
    }
    if matches!(trimmed, ">" | "›" | "❯") {
        Some("")
    } else {
        None
    }
}

fn is_agent_separator_line(trimmed: &str) -> bool {
    let mut count = 0;
    for ch in trimmed.chars().filter(|ch| !ch.is_whitespace()) {
        if !matches!(
            ch,
            '-' | '=' | '_' | '─' | '━' | '═' | '┄' | '┈' | '•' | '·'
        ) {
            return false;
        }
        count += 1;
    }
    count >= 3
}

fn starts_with_time_usage(trimmed: &str) -> bool {
    let mut chars = trimmed.chars();
    let first = chars.next();
    let second = chars.next();
    matches!((first, second), (Some(a), Some(':')) if a.is_ascii_digit())
        || matches!(
            (first, second, chars.next(), chars.next()),
            (Some(a), Some(b), Some(':'), Some(_)) if a.is_ascii_digit() && b.is_ascii_digit()
        )
}

fn contains_case_insensitive(haystack: &str, needle: &str) -> bool {
    !needle.trim().is_empty()
        && haystack
            .to_ascii_lowercase()
            .contains(&needle.to_ascii_lowercase())
}

/// Case-insensitive whole-word containment. Unlike `contains_case_insensitive`,
/// the needle must be bounded by non-alphanumeric characters (or the string
/// edges), so a short agent pattern like "amp" no longer matches inside
/// ordinary words such as "example" or "sample". Used only on the loose
/// title/visible-text detection paths, where plain substring matching produced
/// false positives on normal shell / ssh output. `haystack_lower` is assumed
/// already ASCII-lowercased; `needle` is lowercased here.
/// Bytes that *glue* a token to a neighbour rather than ending a word: path
/// separators, hyphenated compounds, HTML entities, dotted identifiers.
///
/// Treating them as plain boundaries is why `&amp;`, `/opt/amp-tools` and
/// `amp-hour` all matched the pattern "amp". They still count as boundaries when
/// they behave like punctuation — nothing alphanumeric on their far side — so
/// `starting codex.` keeps matching.
const WORD_GLUE_BYTES: &[u8] = b"-_/\\.:&;@+#~";

fn word_boundary_before(bytes: &[u8], idx: usize) -> bool {
    if idx == 0 {
        return true;
    }
    let previous = bytes[idx - 1];
    !previous.is_ascii_alphanumeric() && !WORD_GLUE_BYTES.contains(&previous)
}

fn word_boundary_after(bytes: &[u8], end: usize) -> bool {
    if end >= bytes.len() {
        return true;
    }
    let next = bytes[end];
    if next.is_ascii_alphanumeric() {
        return false;
    }
    if WORD_GLUE_BYTES.contains(&next) {
        // Glue only ends a word when nothing follows it, i.e. it is trailing
        // punctuation rather than joining the token to something else.
        return bytes
            .get(end + 1)
            .is_none_or(|following| !following.is_ascii_alphanumeric());
    }
    true
}

fn contains_word_lower(haystack_lower: &str, needle: &str) -> bool {
    let needle = needle.trim().to_ascii_lowercase();
    if needle.is_empty() {
        return false;
    }
    let bytes = haystack_lower.as_bytes();
    let mut start = 0;
    while let Some(pos) = haystack_lower[start..].find(needle.as_str()) {
        let idx = start + pos;
        let after = idx + needle.len();
        if word_boundary_before(bytes, idx) && word_boundary_after(bytes, after) {
            return true;
        }
        start = idx + 1;
    }
    false
}

fn built_in_agent_adapters() -> &'static config::AgentAdaptersConfig {
    &BUILT_IN_AGENT_ADAPTERS
}

fn cached_regex_matches(haystack: &str, pattern: &str) -> bool {
    let pattern = pattern.trim();
    if pattern.is_empty() || pattern.len() > MAX_AGENT_PATTERN_LEN {
        return false;
    }
    let mut cache = AGENT_PATTERN_REGEX_CACHE.lock().unwrap();
    if !cache.contains_key(pattern) {
        if cache.len() >= AGENT_PATTERN_REGEX_CACHE_LIMIT {
            cache.clear();
        }
        let compiled = match RegexBuilder::new(pattern).case_insensitive(true).build() {
            Ok(regex) => Some(regex),
            Err(err) => {
                log::warn!(
                    "ignoring invalid agent_ui regex pattern {:?}: {}",
                    pattern,
                    err
                );
                None
            }
        };
        cache.insert(pattern.to_string(), compiled);
    }
    cache
        .get(pattern)
        .and_then(|regex| regex.as_ref())
        .map(|regex| regex.is_match(haystack))
        .unwrap_or(false)
}

fn agent_pattern_matches(haystack: &str, pattern: &str) -> bool {
    let pattern = pattern.trim();
    if pattern.len() > MAX_AGENT_PATTERN_LEN + 3 {
        return false;
    }
    if let Some(regex) = pattern.strip_prefix("re:") {
        cached_regex_matches(haystack, regex)
    } else {
        contains_case_insensitive(haystack, pattern)
    }
}

/// Like `agent_pattern_matches` but assumes `haystack_lower` is already ASCII-lowercased,
/// avoiding a redundant allocation inside `contains_case_insensitive`.
fn agent_pattern_matches_pre_lowered(haystack_lower: &str, pattern: &str) -> bool {
    let pattern = pattern.trim();
    if pattern.len() > MAX_AGENT_PATTERN_LEN + 3 {
        return false;
    }
    if let Some(regex) = pattern.strip_prefix("re:") {
        // regex is built with case_insensitive(true), safe to pass pre-lowered text
        cached_regex_matches(haystack_lower, regex)
    } else {
        // haystack is already lowercase; only lowercase the needle
        !pattern.trim().is_empty() && haystack_lower.contains(&pattern.to_ascii_lowercase())
    }
}

/// Word-boundary variant of `agent_pattern_matches_pre_lowered`, used by the
/// title and visible-text detection paths. Regex patterns (`re:`) keep their
/// exact semantics; plain patterns must match as whole words so a short
/// literal like "amp" does not fire on "example"/"sample" in ordinary output.
fn agent_word_pattern_matches_pre_lowered(haystack_lower: &str, pattern: &str) -> bool {
    let pattern = pattern.trim();
    if pattern.len() > MAX_AGENT_PATTERN_LEN + 3 {
        return false;
    }
    if let Some(regex) = pattern.strip_prefix("re:") {
        cached_regex_matches(haystack_lower, regex)
    } else {
        contains_word_lower(haystack_lower, pattern)
    }
}

fn adapter_patterns<'a>(
    adapter: Option<&'a AgentAdapterConfig>,
    field: PatternField,
) -> Vec<String> {
    match adapter {
        Some(adapter) => match field {
            PatternField::Visible => adapter.visible_patterns.clone(),
            PatternField::Strip => adapter.strip_patterns.clone(),
            PatternField::Model => adapter.model_patterns.clone(),
        },
        None => built_in_agent_adapters()
            .values()
            .flat_map(|adapter| match field {
                PatternField::Visible => adapter.visible_patterns.clone(),
                PatternField::Strip => adapter.strip_patterns.clone(),
                PatternField::Model => adapter.model_patterns.clone(),
            })
            .collect(),
    }
}

#[derive(Clone, Copy)]
#[allow(dead_code)]
enum PatternField {
    Visible,
    Strip,
    Model,
}

/// Leading whitespace and TUI decoration removed, so an anchored strip pattern
/// still matches chrome that the agent draws inside a frame or behind a bullet:
/// `│ Tips: …`, `▎ Model: …`, `⏺ …`. `%` is deliberately *not* decoration —
/// two built-in strip patterns start with it.
fn strip_agent_line_decoration(line: &str) -> &str {
    line.trim_start_matches(|ch: char| {
        ch.is_whitespace()
            || matches!(
                ch,
                '│' | '┃'
                    | '▎'
                    | '▏'
                    | '▌'
                    | '▐'
                    | '|'
                    | '⏺'
                    | '●'
                    | '○'
                    | '•'
                    | '·'
                    | '‣'
                    | '▪'
            )
    })
}

/// Plain strip patterns match only at the *start* of a transcript line (after
/// decoration) and must end on a word boundary; `re:` patterns keep their exact
/// unanchored meaning.
///
/// Unanchored substring matching deleted real content: the built-in Claude list
/// carries bare `"tokens"`, `"model:"`, `"cwd:"` and `"expires"`, all of which
/// occur in ordinary agent prose, and when the adapter is unknown
/// `adapter_patterns(None, Strip)` applies every built-in adapter's list at
/// once. Chrome that appears mid-line is caught by the structural rules in
/// `is_agent_transcript_chrome_line` instead, and a user who genuinely needs a
/// mid-line literal can spell it as a `re:` pattern.
fn agent_strip_pattern_matches(trimmed: &str, pattern: &str) -> bool {
    let pattern = pattern.trim();
    if pattern.is_empty() || pattern.len() > MAX_AGENT_PATTERN_LEN + 3 {
        return false;
    }
    if pattern.starts_with("re:") {
        return agent_pattern_matches(trimmed, pattern);
    }

    let haystack = strip_agent_line_decoration(trimmed).to_ascii_lowercase();
    let needle = pattern.to_ascii_lowercase();
    haystack.starts_with(&needle) && word_boundary_after(haystack.as_bytes(), needle.len())
}

/// Oldest-wait-first ordering for the waiting queue. `None` (degenerate
/// sort key) sorts first, then by earliest entered-at instant.
pub(crate) fn sort_waiting_queue(
    mut queue: Vec<(PaneId, Option<Instant>)>,
) -> Vec<(PaneId, Option<Instant>)> {
    queue.sort_by_key(|(_, entered)| *entered);
    queue
}

/// One pane's queue-relevant timestamps: `(pane, waiting_since,
/// unseen_exited_since, acknowledged_at)`.
pub(crate) type WaitingQueueEntry = (PaneId, Option<Instant>, Option<Instant>, Option<Instant>);

/// Waiting-queue membership from raw detection-cache entries. A pane belongs
/// when it is either waiting or exited-unseen, and has not been acknowledged.
/// The active pane of a focused window is excluded too, which covers the frame
/// between a click and the next detection pass recording the acknowledgement.
/// Empty in, empty out — which is what hides the rail chip and clears the dock
/// badge at zero.
pub(crate) fn build_waiting_queue<I>(
    entries: I,
    focused_active: Option<PaneId>,
) -> Vec<(PaneId, Option<Instant>)>
where
    I: IntoIterator<Item = WaitingQueueEntry>,
{
    let queue: Vec<(PaneId, Option<Instant>)> = entries
        .into_iter()
        .filter_map(|(pane_id, waiting, unseen, acknowledged)| {
            if focused_active == Some(pane_id) || acknowledged.is_some() {
                return None;
            }
            waiting.or(unseen).map(|at| (pane_id, Some(at)))
        })
        .collect();
    sort_waiting_queue(queue)
}

/// Precedence between the three ring treatments a row can carry: the throbber
/// outranks the departing ripple, which outranks the standing waiting glow. Two
/// treatments on one row read as a rendering fault, and the glow is the one that
/// can afford to wait — unlike the other two it has no end time of its own.
fn waiting_glow_survives(spin: Option<f32>, resolve: Option<f32>, queued: bool) -> bool {
    queued && spin.is_none() && resolve.is_none()
}

/// Whether one pane would appear in [`build_waiting_queue`], without building
/// the queue. Expressed in terms of that function so the row glow and the rail
/// chip can never disagree about who is waiting — in particular about the
/// acknowledgement, which is what clears the glow again.
pub(crate) fn is_waiting_queued(entry: WaitingQueueEntry, focused_active: Option<PaneId>) -> bool {
    !build_waiting_queue([entry], focused_active).is_empty()
}

/// Queue entry timestamp for a waiting pane: set on the first frame it shows
/// `WaitingForInput`, kept while it stays waiting, cleared when the status
/// moves on. A later re-prompt therefore re-enters the queue with a fresh
/// timestamp rather than inheriting the old one. Deliberately NOT throttled —
/// throttling applies to notification surfaces only, never to queue truth.
pub(crate) fn next_waiting_since(
    previous: Option<Instant>,
    is_waiting: bool,
    now: Instant,
) -> Option<Instant> {
    if is_waiting {
        previous.or(Some(now))
    } else {
        None
    }
}

/// One look at a waiting pane: the next `(focused_since, acknowledged_at)`.
///
/// Focus has to be held for `dwell` without a break before the visit counts as
/// the acknowledgement; leaving earlier restarts the clock, so tabbing through a
/// pane on the way to another leaves its glow alone. An acknowledgement, once
/// given, is kept until the episode ends — the caller resets it then.
pub(crate) fn next_waiting_ack(
    waiting: bool,
    focused: bool,
    focused_since: Option<Instant>,
    acknowledged_at: Option<Instant>,
    now: Instant,
    dwell: Duration,
) -> (Option<Instant>, Option<Instant>) {
    if !waiting || acknowledged_at.is_some() {
        return (None, acknowledged_at);
    }
    if !focused {
        return (None, None);
    }
    let since = focused_since.unwrap_or(now);
    if now.saturating_duration_since(since) >= dwell {
        (None, Some(now))
    } else {
        (Some(since), None)
    }
}

/// `agent_ui.waiting_settle_after_ms` as a duration, `None` when it is `0`
/// (never settle by time).
pub(crate) fn waiting_settle_after(ms: u64) -> Option<Duration> {
    (ms > 0).then(|| Duration::from_millis(ms))
}

/// Whether a wait has gone on long enough to count as seen without a visit.
pub(crate) fn waiting_settled_by_time(
    waiting_since: Option<Instant>,
    settle_after: Option<Duration>,
    now: Instant,
) -> bool {
    match (waiting_since, settle_after) {
        (Some(since), Some(after)) => now.saturating_duration_since(since) >= after,
        _ => false,
    }
}

/// Whether a waiting agent's row still carries the amber "waiting" look
/// (ring, label, dot, group count) rather than the grey "ready" one.
///
/// It goes grey once the wait has been seen -- the same acknowledgement that
/// clears the glow and the queue -- unless `settles_when_seen` is off, and in
/// any case once it has waited `settle_after`.
pub(crate) fn waiting_row_is_unseen(
    waiting: bool,
    waiting_since: Option<Instant>,
    acknowledged_at: Option<Instant>,
    settles_when_seen: bool,
    settle_after: Option<Duration>,
    now: Instant,
) -> bool {
    if !waiting || (settles_when_seen && acknowledged_at.is_some()) {
        return false;
    }
    !waiting_settled_by_time(waiting_since, settle_after, now)
}

/// Exited-unseen timestamp: set when a real agent identity is lost while the
/// window is unfocused, cleared when the pane is (still) an agent or the
/// window has focus.
pub(crate) fn next_unseen_exited_since(
    previous: Option<Instant>,
    prev_was_agent: bool,
    now_is_agent: bool,
    window_unfocused: bool,
    now: Instant,
) -> Option<Instant> {
    if prev_was_agent && !now_is_agent && window_unfocused {
        previous.or(Some(now))
    } else if now_is_agent || !window_unfocused {
        None
    } else {
        previous
    }
}

/// Should a herd row still be showing its attention mark?
///
/// Two ways to stop: the user is looking at the agent's pane right now, or they
/// looked at it earlier during this same attention episode. A detached agent has
/// no pane to look at, so nothing can acknowledge it and the mark stands.
///
/// This is the herd list's counterpart to `is_waiting_queued`; the two are
/// separate because they answer to different status models, but the
/// focus-is-the-acknowledgement rule is deliberately the same.
pub(crate) fn herd_attention_is_live(
    is_attention: bool,
    pane_id: Option<PaneId>,
    focused_active_pane: Option<PaneId>,
    acknowledged: bool,
) -> bool {
    if !is_attention || acknowledged {
        return false;
    }
    match pane_id {
        Some(pane_id) => focused_active_pane != Some(pane_id),
        None => true,
    }
}

/// Pick the next pane for `CycleWaitingAgent` from an oldest-first queue:
/// the entry after `current`, wrapping around; the oldest entry when
/// `current` is not itself waiting; `None` when the queue is empty.
pub(crate) fn cycle_waiting_target(queue: &[PaneId], current: PaneId) -> Option<PaneId> {
    if queue.is_empty() {
        return None;
    }
    match queue.iter().position(|&id| id == current) {
        Some(pos) => Some(queue[(pos + 1) % queue.len()]),
        None => queue.first().copied(),
    }
}

/// Compact human-readable token count, e.g. `340K`, `1.2M`, `12.4B`.
fn format_tokens(n: u64) -> String {
    if n >= 1_000_000_000 {
        format!("{:.1}B", n as f64 / 1_000_000_000.)
    } else if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1_000_000.)
    } else if n >= 1_000 {
        format!("{:.0}K", n as f64 / 1_000.)
    } else {
        n.to_string()
    }
}

fn is_agent_transcript_chrome_line(line: &str, adapter: Option<&AgentAdapterConfig>) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() || is_agent_separator_line(trimmed) {
        return true;
    }

    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("⏵⏵") || lower.starts_with("▶▶") || lower.starts_with("▸▸") {
        return true;
    }
    if (starts_with_time_usage(trimmed)
        && (lower.contains("tokens") || lower.contains("reset") || lower.contains("ctx")))
        || (lower.contains("tokens") && (trimmed.contains('│') || trimmed.contains('┃')))
        || (lower.contains("% used") && lower.contains("% left"))
    {
        return true;
    }
    if matches!(trimmed.chars().next(), Some('✻' | '✽' | '✶' | '✢' | '*')) {
        return true;
    }
    // Usage/progress bars drawn from block glyphs. Anchored strip patterns can
    // no longer reach the text that trails such a bar, so match the bar itself.
    if trimmed
        .chars()
        .any(|ch| matches!(ch, '█' | '░' | '▓' | '▒'))
    {
        return true;
    }

    adapter_patterns(adapter, PatternField::Strip)
        .iter()
        .any(|pattern| agent_strip_pattern_matches(trimmed, pattern))
}

fn trim_blank_edges(lines: &mut Vec<String>) {
    while lines
        .first()
        .map(|line| line.trim().is_empty())
        .unwrap_or(false)
    {
        lines.remove(0);
    }
    while lines
        .last()
        .map(|line| line.trim().is_empty())
        .unwrap_or(false)
    {
        lines.pop();
    }
}

fn push_agent_transcript_line(lines: &mut Vec<String>, text: String) {
    if text.trim().is_empty() {
        if !lines.is_empty()
            && !lines
                .last()
                .map(|line| line.trim().is_empty())
                .unwrap_or(false)
        {
            lines.push(String::new());
        }
    } else {
        lines.push(text.trim_end().to_string());
    }
}

/// Whether everything before the first user prompt may be treated as the
/// agent's start-up banner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AgentBannerSkip {
    /// The head of the text really is the start of the pane's history, so
    /// anything before the first prompt is banner/pre-agent shell output.
    Allowed,
    /// The head is mid-conversation — the pane evicted older rows, or the copy
    /// window was clipped — so nothing before the first prompt may be assumed
    /// to be a banner. Dropping it there is what made "Copy conversation"
    /// behave like "copy the last message".
    Forbidden,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AgentTranscriptRole {
    User,
    Agent,
}

/// The single cleaning pass. Roles fall out of the classification that already
/// happens per line, so the Markdown renderer no longer re-scans `raw` once per
/// output line (O(n²)) nor attributes roles by string equality — which
/// relabelled an agent line that happened to repeat a prompt verbatim.
fn clean_agent_transcript_entries(
    raw: &str,
    adapter: Option<&AgentAdapterConfig>,
    banner: AgentBannerSkip,
) -> Vec<(AgentTranscriptRole, String)> {
    let banner_end = match banner {
        AgentBannerSkip::Allowed => raw.lines().position(is_agent_user_prompt_line),
        AgentBannerSkip::Forbidden => None,
    };

    let mut entries: Vec<(AgentTranscriptRole, String)> = Vec::new();
    let mut push = |role: AgentTranscriptRole, text: String| {
        if text.trim().is_empty() {
            if entries
                .last()
                .is_some_and(|(_, last)| !last.trim().is_empty())
            {
                entries.push((role, String::new()));
            }
        } else {
            entries.push((role, text.trim_end().to_string()));
        }
    };

    for (idx, line) in raw.lines().enumerate() {
        if banner_end.is_some_and(|end| idx < end) {
            continue;
        }
        if line.trim().is_empty() {
            push(AgentTranscriptRole::Agent, String::new());
            continue;
        }
        // The prompt check comes first: after decoration stripping, a user
        // prompt such as `❯ tokens are cheap now` would anchor on a strip
        // pattern and be deleted. Prompt-shaped lines are never chrome.
        if is_agent_user_prompt_line(line) {
            let prompt = split_agent_user_prompt_line(line).unwrap_or("");
            push(AgentTranscriptRole::User, prompt.to_string());
            continue;
        }
        if is_agent_transcript_chrome_line(line, adapter) {
            continue;
        }
        push(AgentTranscriptRole::Agent, clean_agent_content_line(line));
    }

    while entries
        .first()
        .is_some_and(|(_, text)| text.trim().is_empty())
    {
        entries.remove(0);
    }
    while entries
        .last()
        .is_some_and(|(_, text)| text.trim().is_empty())
    {
        entries.pop();
    }
    entries
}

fn clean_agent_conversation_transcript_with(
    raw: &str,
    adapter: Option<&AgentAdapterConfig>,
    banner: AgentBannerSkip,
) -> String {
    clean_agent_transcript_entries(raw, adapter, banner)
        .into_iter()
        .map(|(_, text)| text)
        .collect::<Vec<_>>()
        .join("\n")
}

fn clean_agent_conversation_transcript(raw: &str, adapter: Option<&AgentAdapterConfig>) -> String {
    clean_agent_conversation_transcript_with(raw, adapter, AgentBannerSkip::Allowed)
}

fn clean_agent_last_message_transcript(raw: &str, adapter: Option<&AgentAdapterConfig>) -> String {
    let mut current = Vec::new();
    let mut last_message = Vec::new();

    for line in raw.lines() {
        if line.trim().is_empty() {
            push_agent_transcript_line(&mut current, String::new());
            continue;
        }
        // Prompt before chrome, for the same reason as in
        // `clean_agent_transcript_entries`: an anchored strip pattern must not
        // be able to swallow a user prompt and merge two turns into one.
        if is_agent_user_prompt_line(line) {
            trim_blank_edges(&mut current);
            if !current.is_empty() {
                last_message = current;
            }
            current = Vec::new();
            continue;
        }
        if is_agent_transcript_chrome_line(line, adapter) {
            continue;
        }
        push_agent_transcript_line(&mut current, clean_agent_content_line(line));
    }

    trim_blank_edges(&mut current);
    if !current.is_empty() {
        last_message = current;
    }
    trim_blank_edges(&mut last_message);
    last_message.join("\n")
}

fn agent_copy_payload_from_text(
    action: &AgentCopyAction,
    raw_transcript: &str,
    summary: &str,
    adapter: Option<&AgentAdapterConfig>,
) -> String {
    match action {
        AgentCopyAction::Conversation => {
            clean_agent_conversation_transcript(raw_transcript, adapter)
        }
        AgentCopyAction::Markdown => clean_agent_markdown_transcript(raw_transcript, adapter),
        AgentCopyAction::LastAgentMessage => {
            clean_agent_last_message_transcript(raw_transcript, adapter)
        }
        AgentCopyAction::Summary => summary.to_string(),
    }
}

fn clean_agent_markdown_transcript_with(
    raw: &str,
    adapter: Option<&AgentAdapterConfig>,
    banner: AgentBannerSkip,
) -> String {
    let entries = clean_agent_transcript_entries(raw, adapter, banner);
    let mut sections: Vec<String> = Vec::new();
    let mut current_role: Option<AgentTranscriptRole> = None;
    let mut current: Vec<String> = Vec::new();
    let flush =
        |role: Option<AgentTranscriptRole>, lines: &mut Vec<String>, out: &mut Vec<String>| {
            let Some(role) = role else {
                return;
            };
            trim_blank_edges(lines);
            if lines.is_empty() {
                return;
            }
            let heading = match role {
                AgentTranscriptRole::User => "User",
                AgentTranscriptRole::Agent => "Agent",
            };
            out.push(format!("## {heading}\n\n{}", lines.join("\n")));
        };

    for (role, text) in entries {
        // Blank separators belong to whichever section is open; they must not
        // open a section of their own.
        if text.trim().is_empty() {
            push_agent_transcript_line(&mut current, String::new());
            continue;
        }
        if current_role != Some(role) {
            flush(current_role, &mut current, &mut sections);
            current_role = Some(role);
            current = Vec::new();
        }
        push_agent_transcript_line(&mut current, text);
    }
    flush(current_role, &mut current, &mut sections);
    sections.join("\n\n")
}

fn clean_agent_markdown_transcript(raw: &str, adapter: Option<&AgentAdapterConfig>) -> String {
    clean_agent_markdown_transcript_with(raw, adapter, AgentBannerSkip::Allowed)
}

pub(crate) fn agent_transcript_start(scrollback_top: isize, end: isize, max_rows: isize) -> isize {
    scrollback_top.max(end.saturating_sub(max_rows.max(1)))
}

/// Physical-row windows covering `start..end`, so one copy never asks the pane
/// for its whole buffer in a single call. Pure, so the coverage/termination
/// property is unit-testable without a `Pane`.
pub(crate) fn agent_transcript_chunks(
    start: isize,
    end: isize,
    chunk: isize,
) -> Vec<std::ops::Range<isize>> {
    let mut chunks = Vec::new();
    if end <= start {
        return chunks;
    }
    let chunk = if chunk <= 0 { end - start } else { chunk };
    let mut row = start;
    while row < end {
        let next = row.saturating_add(chunk).min(end);
        chunks.push(row..next);
        row = next;
    }
    chunks
}

/// Pane text as scraped, plus what the scrape could not deliver.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct AgentRawTranscript {
    text: String,
    /// Older rows are still in the pane but fell outside the copy window.
    clipped: bool,
    /// The first row read is the earliest row the pane remembers, so a start-up
    /// banner ahead of the first prompt may legitimately be skipped.
    head_is_session_start: bool,
}

impl AgentRawTranscript {
    fn banner_skip(&self) -> AgentBannerSkip {
        if self.head_is_session_start {
            AgentBannerSkip::Allowed
        } else {
            AgentBannerSkip::Forbidden
        }
    }
}

/// Which rung of the fallback ladder produced the copied text. Reported in the
/// toast so a cleanup failure is visible instead of an empty clipboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AgentCopySource {
    /// The cleaned transcript, i.e. what the menu item promised.
    Transcript,
    /// Cleaning removed everything, so the untouched pane text was copied.
    RawPaneText,
    /// There was no transcript at all; the agent details were copied instead.
    Summary,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AgentCopyPayload {
    pub text: String,
    pub source: AgentCopySource,
    pub clipped: bool,
}

/// The fallback ladder and the clipped marker, on top of the unchanged
/// `agent_copy_payload_from_text`. Never yields an empty payload while any of
/// the raw transcript or the summary carries text.
fn agent_copy_payload_from_raw(
    action: &AgentCopyAction,
    raw: &AgentRawTranscript,
    summary: &str,
    adapter: Option<&AgentAdapterConfig>,
) -> AgentCopyPayload {
    if matches!(action, AgentCopyAction::Summary) {
        return AgentCopyPayload {
            text: summary.to_string(),
            source: AgentCopySource::Summary,
            clipped: false,
        };
    }

    let banner = raw.banner_skip();
    let cleaned = match action {
        AgentCopyAction::Conversation => {
            clean_agent_conversation_transcript_with(&raw.text, adapter, banner)
        }
        AgentCopyAction::Markdown => {
            clean_agent_markdown_transcript_with(&raw.text, adapter, banner)
        }
        AgentCopyAction::LastAgentMessage => {
            let message = clean_agent_last_message_transcript(&raw.text, adapter);
            if message.trim().is_empty() {
                clean_agent_conversation_transcript_with(&raw.text, adapter, banner)
            } else {
                message
            }
        }
        AgentCopyAction::Summary => unreachable!("handled above"),
    };

    let (text, source) = if !cleaned.trim().is_empty() {
        (cleaned, AgentCopySource::Transcript)
    } else if !raw.text.trim().is_empty() {
        (raw.text.clone(), AgentCopySource::RawPaneText)
    } else {
        (summary.to_string(), AgentCopySource::Summary)
    };

    // The marker is prepended after cleaning: inside the raw text it would sit
    // in the banner-skip region and be eaten by the cleaner.
    let clipped = raw.clipped && source != AgentCopySource::Summary;
    let text = if clipped && !text.trim().is_empty() {
        format!("{AGENT_TRANSCRIPT_CLIPPED_MARKER}\n{text}")
    } else {
        text
    };

    AgentCopyPayload {
        text,
        source,
        clipped,
    }
}

/// What the toast should say, given the action and which rung produced the
/// text. Pure, so the toast can never claim a success that did not happen.
fn agent_copy_toast_message(action: &AgentCopyAction, payload: &AgentCopyPayload) -> String {
    if payload.text.trim().is_empty() {
        return "Nothing to copy from this pane".to_string();
    }
    let base = match payload.source {
        AgentCopySource::Summary => match action {
            AgentCopyAction::Summary => "Copied the agent details",
            _ => "No transcript in this pane; copied the agent details instead",
        },
        AgentCopySource::RawPaneText => {
            "Transcript cleanup found nothing; copied the raw pane text"
        }
        AgentCopySource::Transcript => match action {
            AgentCopyAction::Conversation => "Copied the agent conversation",
            AgentCopyAction::Markdown => "Copied the agent conversation as Markdown",
            AgentCopyAction::LastAgentMessage => "Copied the latest agent message",
            AgentCopyAction::Summary => "Copied the agent details",
        },
    };
    if payload.clipped {
        format!("{base} (older scrollback was not available)")
    } else {
        base.to_string()
    }
}

/// Horizontal padding either side of the sessions button's glyph. Small on
/// purpose: this is the compact sibling of the Worktree / SSH / New Tab pills,
/// not a full-width row.
const SESSIONS_BUTTON_PAD_X: f32 = 6.0;

/// Geometry of the agent section's sessions button: the pill, and the glyph
/// inside it.
///
/// The glyph occupies one terminal *column*, so it centres on `cell_w`.
/// Centring it on `cell_h` instead parks it left of centre by half the
/// difference between the two, which in a fixed-pitch font — where a cell is
/// roughly twice as tall as it is wide — is most of a character.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SessionsButtonLayout {
    pub x: f32,
    pub w: f32,
    pub glyph_x: f32,
}

fn sessions_button_layout(
    section_x: f32,
    section_w: f32,
    pad: f32,
    cell_w: f32,
    dpi_scale: f32,
) -> SessionsButtonLayout {
    let w = cell_w + SESSIONS_BUTTON_PAD_X * dpi_scale * 2.;
    let x = section_x + section_w - pad - w;
    SessionsButtonLayout {
        x,
        w,
        glyph_x: x + (w - cell_w) * 0.5,
    }
}

fn pane_toolbelt_button_width(label: &str, cell_width: usize, dpi_scale: f32) -> f32 {
    let text_w = label.chars().count() as f32 * cell_width as f32;
    (text_w + PANE_TOOLBELT_BUTTON_PAD_X * dpi_scale * 2.)
        .max(PANE_TOOLBELT_MIN_BUTTON_W * dpi_scale)
}

fn pane_toolbelt_button_area(buttons: &[(&str, PaneToolbeltAction, f32)]) -> f32 {
    let widths = buttons.iter().map(|(_, _, width)| *width).sum::<f32>();
    widths + buttons.len().saturating_sub(1) as f32 * FLOAT_GAP
}

/// Order buttons are dropped in when the strip is too narrow, first dropped
/// first. Stop and Copy are absent on purpose: Stop is the only mouse path to
/// halt a runaway agent, and Copy is the one action that never needs trust.
const PANE_TOOLBELT_TRIM_ORDER: &[PaneToolbeltAction] = &[
    PaneToolbeltAction::DockInput,
    PaneToolbeltAction::Compose,
    PaneToolbeltAction::Diff,
    PaneToolbeltAction::OpenLogs,
    PaneToolbeltAction::Attach,
    PaneToolbeltAction::Resume,
];

fn trim_pane_toolbelt_buttons(buttons: &mut Vec<(&str, PaneToolbeltAction, f32)>, max_area: f32) {
    while !buttons.is_empty() && pane_toolbelt_button_area(buttons) > max_area {
        let remove_idx = PANE_TOOLBELT_TRIM_ORDER
            .iter()
            .find_map(|action| {
                buttons
                    .iter()
                    .position(|(_, candidate, _)| candidate == action)
            })
            // Everything droppable is gone: fall back to the rightmost
            // non-Copy button, then to the last one standing.
            .or_else(|| {
                buttons
                    .iter()
                    .rposition(|(_, action, _)| action != &PaneToolbeltAction::CopyMenu)
            })
            .unwrap_or(buttons.len() - 1);
        buttons.remove(remove_idx);
    }
}

/// Whole glyph cells that fit *entirely* inside `pixel_width`.
///
/// `render_screen_line` does not clip glyphs: it stops only once a glyph's left
/// edge has passed `pixel_width`, so the glyph straddling the boundary is
/// painted at full size and overhangs the region. Every sidebar caller must
/// therefore derive its cell count from the same pixel width it passes down.
/// Returns 0 — draw nothing — for a region narrower than one cell, rather than
/// forcing a cell that cannot fit.
/// Roughly how many characters of chrome text fit into `pixel_width`.
///
/// The sidebar's labels are drawn in a proportional font whose characters
/// are on average narrower than a terminal cell, so counting whole cells cut
/// labels well before they ran out of room. This counts a little generously
/// instead; a label that turns out too wide is still cut to the pixel, with
/// an ellipsis, where it is drawn.
pub(crate) fn chrome_text_cols(pixel_width: f32, cell_width: usize) -> usize {
    if cell_width == 0 || !pixel_width.is_finite() || pixel_width < cell_width as f32 {
        return 0;
    }
    (pixel_width / (cell_width as f32 * CHROME_CHAR_RATIO)) as usize
}

/// Average width of a chrome-font character relative to a terminal cell.
const CHROME_CHAR_RATIO: f32 = 0.8;

pub(crate) fn sidebar_text_cols(pixel_width: f32, cell_width: usize) -> usize {
    if cell_width == 0 || !pixel_width.is_finite() || pixel_width < cell_width as f32 {
        return 0;
    }
    (pixel_width / cell_width as f32) as usize
}

/// Longest prefix of `text` occupying at most `cols` terminal columns.
///
/// Column-aware rather than char-aware: `Line::resize` truncates the *cell*
/// vector, so cutting a double-width grapheme leaves the wide cell as the last
/// cell and it paints a full cell past the region.
pub(crate) fn truncate_to_cols(text: &str, cols: usize) -> &str {
    if cols == 0 {
        return "";
    }
    let mut end = 0;
    let mut width = 0;
    for grapheme in Graphemes::new(text) {
        let grapheme_width = grapheme_column_width(grapheme, None);
        if width + grapheme_width > cols {
            break;
        }
        width += grapheme_width;
        end += grapheme.len();
    }
    &text[..end]
}

/// Like [`truncate_to_cols`] but keeps the *tail*.
///
/// The sidebar search field renders as `"{query}|"`; head-truncating it would
/// hide the caret the user is typing at.
fn truncate_to_cols_from_end(text: &str, cols: usize) -> &str {
    if cols == 0 {
        return "";
    }
    let graphemes: Vec<&str> = Graphemes::new(text).collect();
    let mut start = text.len();
    let mut width = 0;
    for grapheme in graphemes.into_iter().rev() {
        let grapheme_width = grapheme_column_width(grapheme, None);
        if width + grapheme_width > cols {
            break;
        }
        width += grapheme_width;
        start -= grapheme.len();
    }
    &text[start..]
}

/// Widest label variant that fits `cols`, candidates ordered widest first.
///
/// The render region hard-truncates to whole cells with no ellipsis, so instead
/// of letting "Worktree" clip to "Workt" we pick the widest whole variant that
/// fits. `None` means not even the narrowest rung fits, which callers answer by
/// drawing their icon or dot alone.
fn fit_label<'a>(candidates: &[&'a str], cols: usize) -> Option<&'a str> {
    if cols == 0 {
        return None;
    }
    candidates
        .iter()
        .copied()
        .find(|candidate| unicode_column_width(candidate, None) <= cols)
}

/// Like [`truncate_to_cols`] but marks elision with a trailing `…`.
///
/// Use where the caller cannot offer shorter variants to [`fit_label`] and a
/// silent cut would read as data (`"tgzterminal-2"` looks like a real name).
/// The ellipsis is one column wide, so it replaces the last column of the
/// budget; a one-column budget yields the ellipsis alone.
fn truncate_with_ellipsis(text: &str, cols: usize) -> Cow<'_, str> {
    if cols == 0 {
        return Cow::Borrowed("");
    }
    if unicode_column_width(text, None) <= cols {
        return Cow::Borrowed(text);
    }
    let kept = truncate_to_cols(text, cols - 1);
    Cow::Owned(format!("{kept}…"))
}

/// Elide a path from the *head*, keeping the tail: `…/Documents/tgzterminal`.
///
/// The informative end of a path is its last components, so head truncation
/// (which is what an untruncated `paint_text` used to produce by overflowing)
/// hides exactly what the user needs.
fn elide_path_head(text: &str, cols: usize) -> Cow<'_, str> {
    if cols == 0 {
        return Cow::Borrowed("");
    }
    if unicode_column_width(text, None) <= cols {
        return Cow::Borrowed(text);
    }
    let kept = truncate_to_cols_from_end(text, cols - 1);
    Cow::Owned(format!("…{kept}"))
}

/// Split an agent herd row's content columns into `(name_cols, project_cols)`.
///
/// The two labels are painted at opposite ends of the same row, so their column
/// budgets must be disjoint or the glyphs composite on top of each other — the
/// project label is allowed at most a third of the row, always leaves a
/// one-column gap, and is dropped entirely rather than starving the name, which
/// is the row's identity.
fn herd_row_columns(content_cols: usize, project_cols_wanted: usize) -> (usize, usize) {
    /// Below this the name is unreadable, so the project label loses.
    const MIN_NAME_COLS: usize = 6;

    if content_cols == 0 {
        return (0, 0);
    }
    let project = project_cols_wanted.min(content_cols / 3);
    if project == 0 {
        return (content_cols, 0);
    }
    // The gap keeps the two regions from sharing a column.
    let name = content_cols.saturating_sub(project + 1);
    if name < MIN_NAME_COLS {
        return (content_cols, 0);
    }
    (name, project)
}

/// Tokens a herd agent has used so far (input + output), when either side is
/// known.
fn herd_agent_tokens(agent: &crate::agent_herd::HerdAgent) -> Option<u64> {
    match (agent.input_tokens, agent.output_tokens) {
        (None, None) => None,
        (input, output) => Some(input.unwrap_or(0) + output.unwrap_or(0)),
    }
}

/// The right-hand label of a collapsed herd row, within the third of the row
/// that label may use (see `herd_row_columns`): the project and a compact
/// token count when both fit, the count alone when only it does, and
/// otherwise the project as before.
fn herd_row_trailing_label(project: &str, tokens: Option<u64>, content_cols: usize) -> String {
    let Some(tokens) = tokens else {
        return project.to_string();
    };
    let budget = content_cols / 3;
    let count = compact_count(tokens);
    let with_count = if project.is_empty() {
        count.clone()
    } else {
        format!("{project} · {count}")
    };
    if unicode_column_width(&with_count, None) <= budget {
        with_count
    } else if unicode_column_width(&count, None) <= budget {
        // A narrow sidebar: the count is the short half, and the section
        // already lists one project's agents unless switched to "all".
        count
    } else {
        project.to_string()
    }
}

/// Diameter of an agent status dot. Single source of truth: the sidebar tab
/// badge and the launcher button used to disagree (a fixed 7px vs a cell-derived
/// clamp), so the same status read differently in two places.
fn sidebar_status_dot_size(cell_height: f32) -> f32 {
    (cell_height * 0.42).clamp(5., 10.)
}

/// Horizontal space a row reserves for the status dot, dot plus its trailing gap.
fn sidebar_agent_badge_w(cell_height: f32) -> f32 {
    sidebar_status_dot_size(cell_height) + GAP
}

/// Where a row's close control sits, as offsets from the close zone's left edge.
///
/// The `×` is centred *on* the hover button rather than right-aligned on the
/// cell grid. The two used to be positioned by independent expressions off the
/// zone's right edge, which left the button up to 4px left of its glyph and only
/// looked centred around a 20px cell width — the button's side saturates at
/// `CLOSE_ZONE_W - 8`, while `cell_width` keeps growing with DPI. Returning both
/// from one function is what stops them drifting apart again.
struct SidebarCloseGeometry {
    /// Side of the rounded hover button.
    side: f32,
    /// Left edge of the hover button.
    button_dx: f32,
    /// Left edge of the one-cell glyph.
    glyph_dx: f32,
}

/// `inset` is the gap to the zone's right edge. It is a parameter rather than
/// `CLOSE_BUTTON_INSET` outright because the button also has to clear the agent
/// ring, whose stroke scales with DPI and whose right edge coincides with the
/// close zone's when the sidebar sits on the right.
fn sidebar_close_geometry(
    cell_width: f32,
    cell_height: f32,
    row_height: f32,
    inset: f32,
) -> SidebarCloseGeometry {
    let side = (cell_height + 4.)
        .min(CLOSE_ZONE_W - 8.)
        .min(row_height - 6.)
        .max(18.);
    let button_dx = (CLOSE_ZONE_W - side - inset).max(0.);
    SidebarCloseGeometry {
        side,
        button_dx,
        glyph_dx: (button_dx + side * 0.5 - cell_width * 0.5).max(0.),
    }
}

/// Horizontal space a row reserves for the close control when laying out text.
///
/// Measured to the **button's** left edge, not the glyph's: the hover button is
/// an opaque fill drawn after the label on the same layer, so a reserve that
/// only cleared the glyph let the button paint over the tail of its own title.
/// Smaller than `CLOSE_ZONE_W` (the hit target), which spans the whole row
/// height and extends past the button on both sides.
fn sidebar_close_text_reserve(
    cell_width: f32,
    cell_height: f32,
    row_height: f32,
    inset: f32,
) -> f32 {
    let geometry = sidebar_close_geometry(cell_width, cell_height, row_height, inset);
    (CLOSE_ZONE_W - geometry.button_dx + GAP).min(CLOSE_ZONE_W)
}

/// Stroke width of the agent throbber ring, which is also how far it intrudes
/// from a row's edge.
fn sidebar_ring_stroke(dpi_scale: f32) -> f32 {
    (2. * dpi_scale).max(2.)
}

/// Gap between the close button and the right edge of its zone.
///
/// Wider than [`CLOSE_BUTTON_INSET`] on hidpi so the opaque button clears the
/// agent ring: with the sidebar on the right the close zone's right edge is
/// exactly the ring rect's, and the button is drawn after the ring on the same
/// layer, so a bare 3px inset would eat a slice of the throbber.
fn sidebar_close_inset(dpi_scale: f32) -> f32 {
    CLOSE_BUTTON_INSET.max(sidebar_ring_stroke(dpi_scale) + 1.)
}

/// Horizontal composition of a sidebar row's leading decorations.
///
/// The chevron and the agent status dot are painted *before* the title, so the
/// title's origin **and** its width must both step past them. Getting only the
/// width right is what painted the leading "N: " tab index on top of the
/// chevron and the status dot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SidebarRowColumns {
    /// Only meaningful when `chevron_w > 0`.
    pub chevron_x: f32,
    /// Glyph cell plus its trailing gap; the gap itself is not painted.
    pub chevron_w: f32,
    /// Only meaningful when `badge_w > 0`.
    pub badge_x: f32,
    pub badge_w: f32,
    /// Shared by the title line and the metadata sub-line.
    pub text_x: f32,
    pub text_w: f32,
}

/// Geometry of a tab row's Copy control: the button box, and the glyph in it.
///
/// Deliberately *not* `sidebar_close_geometry`. That one right-aligns its box
/// inside its zone so every row's close button lines up hard against one edge,
/// which is right for the last control on a row. Copy has a neighbour on both
/// sides, so it centres in its own zone instead — right-aligning it parks the
/// icon against the close button with a gap on the other side, which is what
/// "not centred" looks like.
///
/// The glyph centres on `cell_width`, not on the box: it occupies one terminal
/// *column*, and in a fixed-pitch font a cell is about twice as tall as it is
/// wide, so centring on anything else puts it off by most of a character.
fn sidebar_tab_copy_geometry(
    cell_width: f32,
    cell_height: f32,
    row_height: f32,
    zone_w: f32,
) -> SidebarCloseGeometry {
    let side = (cell_height + 4.)
        .min(zone_w - 8.)
        .min(row_height - 6.)
        .max(18.);
    let button_dx = ((zone_w - side) * 0.5).max(0.);
    SidebarCloseGeometry {
        side,
        button_dx,
        glyph_dx: (button_dx + side * 0.5 - cell_width * 0.5).max(0.),
    }
}

/// Width a tab row gives its trailing Copy zone, or `0.` when it cannot fit.
///
/// `title_w` is what is left for the title *after* the chevron, the agent badge
/// and the close reserve have taken their share — i.e. `SidebarRowColumns::text_w`.
/// The icon is kept whenever its box physically fits, and the title gives way
/// instead: Copy is an action people reach for at any sidebar width, and an
/// icon that vanished whenever the sidebar was narrow read as a missing
/// feature. The title is still in the tab bar and the tooltip.
fn sidebar_tab_copy_zone_w(title_w: f32, _cell_width: f32) -> f32 {
    // `sidebar_tab_copy_geometry` never draws a box under 18px, and wants a
    // little air around it. At the 140px drag floor the title area is just
    // under a full zone, so the zone shrinks to what is there rather than
    // letting the icon vanish at the narrowest widths.
    const MIN_COPY_ZONE_W: f32 = 22.;
    if title_w >= MIN_COPY_ZONE_W {
        title_w.min(CLOSE_ZONE_W)
    } else {
        0.
    }
}

fn sidebar_row_columns(
    label_x: f32,
    label_w: f32,
    cell_width: f32,
    cell_height: f32,
    has_chevron: bool,
    has_agent_badge: bool,
) -> SidebarRowColumns {
    let chevron_w = if has_chevron {
        cell_width + CHEVRON_GAP
    } else {
        0.
    };
    let badge_w = if has_agent_badge {
        sidebar_agent_badge_w(cell_height)
    } else {
        0.
    };
    let text_x = label_x + chevron_w + badge_w;
    SidebarRowColumns {
        chevron_x: label_x,
        chevron_w,
        badge_x: label_x + chevron_w,
        badge_w,
        text_x,
        // Clamped at zero rather than at one cell: a region narrower than a
        // glyph must render nothing, not overhang.
        text_w: (label_w - chevron_w - badge_w).max(0.),
    }
}

/// Vertical composition of a row: y offsets from the row top for the title line
/// and, when shown, the metadata sub-line.
fn sidebar_row_text_offsets(
    row_height: f32,
    cell_height: f32,
    show_metadata: bool,
) -> (f32, Option<f32>) {
    if show_metadata {
        // Clamped at the row top: a row too short for two lines (a Compact row
        // that somehow shows metadata) must start inside itself rather than
        // drawing the title above the row.
        let primary = ((row_height - cell_height * 2.) * 0.5).max(0.);
        (primary, Some(primary + cell_height))
    } else {
        (((row_height - cell_height) * 0.5).max(0.), None)
    }
}

/// Padding between a create-row segment's edge and its label.
const FOOTER_SEGMENT_PAD: f32 = 6.;

/// The sidebar button a footer item is drawn as, and back.
pub(crate) fn footer_item_for(item_type: &UIItemType) -> Option<SidebarFooterItem> {
    Some(match item_type {
        UIItemType::SidebarWorktreeButton => SidebarFooterItem::Worktree,
        UIItemType::SidebarDiffPanelButton => SidebarFooterItem::Changes,
        UIItemType::SidebarToolbeltToggle => SidebarFooterItem::Toolbelt,
        UIItemType::SidebarSecureInputToggle => SidebarFooterItem::SecureInput,
        UIItemType::SidebarAgentLaunchButton => SidebarFooterItem::Agent,
        UIItemType::SidebarSshLaunchButton => SidebarFooterItem::Ssh,
        UIItemType::SidebarNewTabButton => SidebarFooterItem::NewTab,
        UIItemType::SidebarFooterAction(item) => *item,
        _ => return None,
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct SidebarAgentHerdMetrics {
    base_row_h: f32,
    header_h: f32,
    pad: f32,
    content_h: f32,
    detail_h: f32,
}

impl SidebarAgentHerdMetrics {
    fn reserved_h(self) -> f32 {
        self.header_h + self.content_h
    }
}

/// How many detail lines a given agent's expanded view will paint, so the
/// section can size its detail block exactly instead of guessing.
fn agent_detail_line_count(
    agent: &crate::agent_herd::HerdAgent,
    show_activity: bool,
    show_tokens: bool,
) -> usize {
    let mut lines = 1; // status · model · elapsed (always present)
    if agent.project_root.is_some() {
        lines += 1;
    }
    if show_activity {
        if agent.activity.is_some() {
            lines += 1;
        }
        if agent.blocked_reason.is_some() {
            lines += 1;
        }
        if agent
            .git_branch
            .as_deref()
            .filter(|b| !b.is_empty())
            .is_some()
        {
            lines += 1;
        }
        if !agent.subagents.is_empty() {
            // The summary line plus the rendered (capped) subagent tree.
            lines += 1 + subagent_tree_line_count(agent);
        }
    }
    if show_tokens
        && (agent.input_tokens.is_some() || agent.output_tokens.is_some() || agent.cost.is_some())
    {
        lines += 1;
    }
    lines
}

/// Most subagent trees are a handful of nodes; cap the rendered depth so a
/// runaway spawn does not push the action buttons off the section.
const SUBAGENT_TREE_MAX_VISIBLE: usize = 12;

/// Depth-first, parent-before-child walk of the subagent tree for rendering.
fn flatten_subagent_nodes<'a>(
    nodes: &'a [crate::agent_herd::SubagentNode],
    out: &mut Vec<&'a crate::agent_herd::SubagentNode>,
) {
    for node in nodes {
        out.push(node);
        flatten_subagent_nodes(&node.children, out);
    }
}

/// How many subagent tree lines an agent's detail will show (capped), plus
/// the trailing "… N more" overflow line when the cap kicks in.
fn subagent_tree_line_count(agent: &crate::agent_herd::HerdAgent) -> usize {
    let mut flat = Vec::new();
    if let Some(activity) = agent.activity.as_ref() {
        flatten_subagent_nodes(&activity.subagent_tree, &mut flat);
    }
    let mut lines = flat.len().min(SUBAGENT_TREE_MAX_VISIBLE);
    if flat.len() > SUBAGENT_TREE_MAX_VISIBLE {
        lines += 1;
    }
    lines
}

fn sidebar_agent_herd_metrics(
    cell_h: f32,
    dpi: f32,
    collapsed: bool,
    agent_count: usize,
    detail_agent: Option<&crate::agent_herd::HerdAgent>,
    show_activity: bool,
    show_tokens: bool,
    max_content_h: Option<f32>,
) -> SidebarAgentHerdMetrics {
    let dpi = dpi.clamp(1.0, 2.5);
    let base_row_h = cell_h + 4.0 * dpi;
    let header_h = cell_h + 8.0 * dpi;
    let pad = 8.0 * dpi;
    let full_detail_h = if !collapsed {
        if let Some(agent) = detail_agent {
            // One line per detail row, plus the action button strip at the
            // bottom. Detail text advances `cell_h + 2*dpi` per line; the
            // button row is `cell_h + 4*dpi`.
            let lines = agent_detail_line_count(agent, show_activity, show_tokens);
            pad + (lines as f32) * (cell_h + 2.0 * dpi) + (cell_h + 4.0 * dpi) + pad
        } else {
            0.0
        }
    } else {
        0.0
    };
    let row_h = base_row_h + 2.0 * dpi;
    let max_rows_without_detail = max_content_h
        .map(|height| (height.max(0.) / row_h).floor() as usize)
        .unwrap_or(agent_count);
    let max_rows_with_detail = max_content_h
        .map(|height| ((height - full_detail_h).max(0.) / row_h).floor() as usize)
        .unwrap_or(agent_count);
    // The detail block is only present when a specific agent was supplied to
    // measure (the expanded one). The first metrics probe passes `None`, so it
    // sizes the plain list; the second call passes the agent and gets the
    // detail height folded into the row budget.
    let detail_h = if detail_agent.is_some() {
        full_detail_h
    } else {
        0.0
    };
    let max_rows = if detail_h > 0.0 {
        max_rows_with_detail
    } else {
        max_rows_without_detail
    };
    let layout_agent_count = agent_count.min(max_rows);
    let content_h = if collapsed {
        0.0
    } else {
        layout_agent_count as f32 * row_h + detail_h
    };

    SidebarAgentHerdMetrics {
        base_row_h,
        header_h,
        pad,
        content_h,
        detail_h,
    }
}

fn sidebar_bottom_controls_top(
    top: f32,
    height: f32,
    row_height: f32,
    bottom_button_rows: f32,
) -> f32 {
    let new_tab_y = top + height - INSET - row_height;
    new_tab_y - GAP - (bottom_button_rows - 1.) * (row_height + GAP)
}

/// Density factor applied to the configured sidebar widths.
///
/// The config values are calibrated for a 2x display, so a 2x display uses them
/// verbatim and a 1x display halves them. Free-standing rather than a method so
/// window creation, which has no `TermWindow` yet, resolves the same width the
/// paint path will.
pub(crate) fn sidebar_width_scale_for_dpi(dpi: f64) -> f32 {
    #[cfg(target_os = "macos")]
    let base_dpi = 72.0_f32;
    #[cfg(not(target_os = "macos"))]
    let base_dpi = 96.0_f32;
    let backing_scale = (dpi as f32 / base_dpi).max(0.1);
    (backing_scale / 2.0).clamp(0.5, 1.25)
}

pub(crate) fn sidebar_collapsed_width_for_config(config: &ConfigHandle, dpi: f64) -> usize {
    let scaled = (config.sidebar_collapsed_width_px as f32 * sidebar_width_scale_for_dpi(dpi))
        .round() as usize;
    if config.sidebar_auto_hide {
        scaled.max(MIN_AUTO_HIDE_RAIL_W)
    } else {
        scaled
    }
}

pub(crate) fn sidebar_expanded_width_for_config(config: &ConfigHandle, dpi: f64) -> usize {
    let scaled =
        (config.sidebar_width_px as f32 * sidebar_width_scale_for_dpi(dpi)).round() as usize;
    scaled.max(sidebar_collapsed_width_for_config(config, dpi))
}

/// Width the window reserves for the sidebar at creation, before any
/// `TermWindow` exists. Mirrors `sidebar_reserved_width` for the initial frame.
pub(crate) fn sidebar_reserved_width_for_config(config: &ConfigHandle, dpi: f64) -> usize {
    if config.sidebar_auto_hide {
        sidebar_collapsed_width_for_config(config, dpi)
    } else {
        sidebar_expanded_width_for_config(config, dpi)
    }
}

/// Label ladders for the sidebar's fixed-width buttons, widest first.
const NEW_TAB_LABELS: [&str; 3] = ["+ New Tab", "+ Tab", "+"];
const SSH_ROW_LABELS: [&str; 3] = ["SSH Connect", "SSH", ">_"];
const SEARCH_PLACEHOLDER_LABELS: [&str; 3] =
    ["Search\u{2026}  > @ / #", "Search\u{2026}", "Search"];

/// What the SSH button says in `cols` columns.
///
/// With a host a click connects to (`default_host`), the button names it: a
/// button that opens a connection must say where to. `SSH · host` when that
/// fits, else the bare host, elided while a few characters of it still fit;
/// below that only the icon is left. Without a default host the click opens
/// the list, and the generic ladder says so.
fn ssh_button_label(default_host: Option<&str>, cols: usize) -> Option<Cow<'static, str>> {
    /// Three characters of the host and the ellipsis.
    const MIN_HOST_COLS: usize = 4;
    match default_host {
        Some(host) => {
            let full = format!("SSH · {host}");
            if unicode_column_width(&full, None) <= cols {
                Some(Cow::Owned(full))
            } else if cols >= MIN_HOST_COLS {
                Some(Cow::Owned(truncate_with_ellipsis(host, cols).into_owned()))
            } else {
                fit_label(&SSH_ROW_LABELS[2..], cols).map(Cow::Borrowed)
            }
        }
        None => fit_label(&SSH_ROW_LABELS, cols).map(Cow::Borrowed),
    }
}

fn compact_label(value: &str, fallback: &str) -> String {
    let label: String = value
        .chars()
        .filter(|c| c.is_alphanumeric())
        .take(2)
        .collect();
    if label.is_empty() {
        fallback.to_string()
    } else {
        label
    }
}

/// Side length (px) of the square icon box in the collapsed auto-hide rail
/// (toggle button, per-tab icon, "+ New Tab"). Must be tall enough to fully
/// enclose a text glyph's line height (`cell_height`) — otherwise ascenders
/// (e.g. the "l" in the Claude "Cl" badge) poke past the rounded pill fill,
/// which is visible because the glyph cell itself renders transparent.
fn sidebar_rail_icon_side(rail_width: f32, cell_height: f32, dpi_scale: f32) -> f32 {
    // Ceiling grows with the (DPI-scaled) font cell height, keeping the
    // original 46px as a scaled floor, so the box has room to grow.
    let rail_ceiling = (cell_height + 12. * dpi_scale).max(46. * dpi_scale);
    // Preferred size leaves a small margin on each side of the strip. Floored
    // at cell_height (+4px) so a narrow collapsed rail can't squeeze the box
    // shorter than the glyph's line height; that floor is itself capped just
    // inside rail_width so the box never spills past both edges of the strip.
    let min_fit = (cell_height + 4.).min(rail_width - 2.).max(1.);
    (rail_width - 8.).max(min_fit).min(rail_ceiling).max(1.)
}

fn compact_tab_symbol(
    title: &str,
    tab_idx: usize,
    agent_kind: Option<&AgentKind>,
    agent_adapter: Option<&AgentAdapterConfig>,
    command: Option<&str>,
    pane_title: Option<&str>,
) -> String {
    if let Some(kind) = agent_kind {
        return adapter_short_label(agent_adapter, kind);
    }

    let lower_title = title.to_ascii_lowercase();
    let lower_pane_title = pane_title.map(str::to_ascii_lowercase).unwrap_or_default();
    if lower_title.contains("worktree") || lower_pane_title.contains("worktree") {
        return "Wt".to_string();
    }

    match command
        .map(|cmd| basename(cmd).to_ascii_lowercase())
        .as_deref()
    {
        Some("bash" | "fish" | "nu" | "powershell" | "pwsh" | "sh" | "zsh") => "$".to_string(),
        Some("vi" | "vim" | "nvim") => "Vi".to_string(),
        Some("emacs") => "Em".to_string(),
        Some("git" | "gh" | "lazygit") => "Gt".to_string(),
        Some("ssh" | "mosh") => "S".to_string(),
        Some("python" | "python3" | "pytest" | "uv") => "Py".to_string(),
        Some("node" | "npm" | "pnpm" | "bun" | "yarn") => "JS".to_string(),
        Some("cargo" | "rustc" | "rust-analyzer") => "Rs".to_string(),
        Some("docker" | "podman") => "Dk".to_string(),
        Some("make" | "cmake" | "ninja") => "Mk".to_string(),
        Some("htop" | "top" | "btop") => "Tp".to_string(),
        Some("less" | "man") => "Pg".to_string(),
        _ => {
            let title = title.trim();
            let title = title
                .strip_prefix(&format!("{}:", tab_idx + 1))
                .map(str::trim_start)
                .unwrap_or(title);
            title
                .chars()
                .find(|c| c.is_alphanumeric())
                .map(|c| c.to_uppercase().collect::<String>())
                .filter(|symbol| !symbol.is_empty())
                .unwrap_or_else(|| ((tab_idx + 1) % 10).to_string())
        }
    }
}

fn compact_tab_color(
    title: &str,
    tab_idx: usize,
    agent_kind: Option<&AgentKind>,
    agent_adapter: Option<&AgentAdapterConfig>,
    command: Option<&str>,
    pane_title: Option<&str>,
) -> LinearRgba {
    if let Some(kind) = agent_kind {
        return adapter_color(agent_adapter, kind);
    }

    let lower_title = title.to_ascii_lowercase();
    let lower_pane_title = pane_title.map(str::to_ascii_lowercase).unwrap_or_default();
    if lower_title.contains("worktree") || lower_pane_title.contains("worktree") {
        return LinearRgba(0.50, 0.58, 0.42, 1.0);
    }

    match command
        .map(|cmd| basename(cmd).to_ascii_lowercase())
        .as_deref()
    {
        Some("bash" | "fish" | "nu" | "powershell" | "pwsh" | "sh" | "zsh") => {
            LinearRgba(0.45, 0.48, 0.52, 1.0)
        }
        Some("vi" | "vim" | "nvim" | "emacs") => LinearRgba(0.34, 0.58, 0.42, 1.0),
        Some("git" | "gh" | "lazygit") => LinearRgba(0.86, 0.36, 0.26, 1.0),
        Some("ssh" | "mosh") => LinearRgba(0.76, 0.60, 0.28, 1.0),
        Some("python" | "python3" | "pytest" | "uv") => LinearRgba(0.30, 0.54, 0.76, 1.0),
        Some("node" | "npm" | "pnpm" | "bun" | "yarn") => LinearRgba(0.42, 0.66, 0.34, 1.0),
        Some("cargo" | "rustc" | "rust-analyzer") => LinearRgba(0.72, 0.42, 0.28, 1.0),
        Some("docker" | "podman") => LinearRgba(0.22, 0.50, 0.78, 1.0),
        Some("make" | "cmake" | "ninja") => LinearRgba(0.62, 0.52, 0.42, 1.0),
        _ => compact_tab_fallback_color(title, tab_idx),
    }
}

fn compact_tab_fallback_color(title: &str, tab_idx: usize) -> LinearRgba {
    const COLORS: [LinearRgba; 10] = [
        LinearRgba(0.86, 0.24, 0.28, 1.0),
        LinearRgba(0.93, 0.48, 0.18, 1.0),
        LinearRgba(0.86, 0.68, 0.22, 1.0),
        LinearRgba(0.30, 0.66, 0.38, 1.0),
        LinearRgba(0.18, 0.62, 0.58, 1.0),
        LinearRgba(0.20, 0.50, 0.78, 1.0),
        LinearRgba(0.45, 0.38, 0.82, 1.0),
        LinearRgba(0.72, 0.34, 0.72, 1.0),
        LinearRgba(0.74, 0.38, 0.48, 1.0),
        LinearRgba(0.48, 0.52, 0.58, 1.0),
    ];
    let hash = title.bytes().fold(tab_idx as usize, |hash, byte| {
        hash.wrapping_mul(31).wrapping_add(byte as usize)
    });
    COLORS[hash % COLORS.len()]
}

fn basename(value: &str) -> String {
    Path::new(value)
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .unwrap_or(value)
        .to_string()
}

fn title_case_value(value: &str, command_like: bool) -> Option<String> {
    let raw = if command_like {
        value
            .split_whitespace()
            .next()
            .map(basename)
            .unwrap_or_else(|| basename(value))
    } else {
        value.trim().to_string()
    };
    let raw = raw.trim();
    if raw.is_empty() || is_generic_shell_title(raw, None) {
        return None;
    }

    let mut label = String::new();
    for word in raw
        .split(['-', '_', '.', ' '])
        .filter(|word| !word.is_empty())
    {
        if !label.is_empty() {
            label.push(' ');
        }
        let mut chars = word.chars();
        if let Some(first) = chars.next() {
            label.extend(first.to_uppercase());
            label.push_str(chars.as_str());
        }
    }

    if label.is_empty() {
        None
    } else {
        Some(label)
    }
}

fn title_case_command(value: &str) -> Option<String> {
    title_case_value(value, true)
}

fn title_case_label(value: &str) -> Option<String> {
    title_case_value(value, false)
}

fn path_label(path: &Path) -> String {
    if is_home_dir(path, dirs_next::home_dir().as_deref()) {
        return "~".to_string();
    }
    path.file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .map(|name| name.to_string())
        .unwrap_or_else(|| path.display().to_string())
}

/// Whether `path` is a home directory: this user's own, or one shaped like a
/// home (`/home/<user>`, `/Users/<user>`, `C:\Users\<user>`) -- a WSL or
/// remote shell's home is not this machine's. Its last segment is the user
/// name, which is what a sidebar label used to show for an agent started
/// there; `~` says the same thing without reading as someone's name.
fn is_home_dir(path: &Path, home: Option<&Path>) -> bool {
    if home.is_some_and(|home| home == path) {
        return true;
    }
    let text = path.to_string_lossy().replace('\\', "/");
    let parts: Vec<&str> = text.split('/').filter(|p| !p.is_empty()).collect();
    let parts = match parts.first() {
        // `C:` (a drive) or a WSL share's `wsl.localhost/<distro>` prefix.
        Some(first) if first.len() == 2 && first.ends_with(':') => &parts[1..],
        Some(first)
            if first.eq_ignore_ascii_case("wsl.localhost")
                || first.eq_ignore_ascii_case("wsl$") =>
        {
            parts.get(2..).unwrap_or(&[])
        }
        _ => &parts[..],
    };
    matches!(parts, [root, _user] if root.eq_ignore_ascii_case("home") || root.eq_ignore_ascii_case("users"))
}

fn is_generic_shell_title(title: &str, command: Option<&str>) -> bool {
    let title = title.trim();
    if title.is_empty() {
        return true;
    }

    let title_lower = title.to_ascii_lowercase();
    let generic_titles = [
        "bash",
        "cmd",
        "cmd.exe",
        "fish",
        "nu",
        "powershell",
        "pwsh",
        "sh",
        "tgzterminal",
        "wezterm",
        "wezterm-gui",
        "wsl",
        "wsl.exe",
        // Windows-side shims that host a WSL session: they name nothing the
        // user cares about, so a tab that "is" one of these has no real title.
        "wslhost",
        "wslhost.exe",
        "wslrelay",
        "wslrelay.exe",
        "ubuntu",
        "ubuntu.exe",
        "zsh",
    ];
    if generic_titles.contains(&title_lower.as_str()) {
        return true;
    }

    command
        .map(|command| title_lower == command.trim().to_ascii_lowercase())
        .unwrap_or(false)
}

fn live_tab_title(tab_title: &str, fallback: &str, command: Option<&str>) -> Option<String> {
    let title = tab_title.trim().trim_start_matches('*').trim();
    if title.is_empty() || title == fallback || is_generic_shell_title(title, command) {
        None
    } else {
        Some(title.to_string())
    }
}

fn looks_like_version_fragment(title: &str) -> bool {
    let title = title.trim();
    !title.is_empty()
        && !title.chars().any(|ch| ch.is_alphabetic())
        && title
            .chars()
            .all(|ch| ch.is_ascii_digit() || matches!(ch, '.' | '-' | '_' | ' ' | ':' | '/'))
}

fn pane_app_title(pane: &Arc<dyn Pane>, command: Option<&str>) -> Option<String> {
    let vars = pane.copy_user_vars();
    for key in ["agent.title", "agent.name", "agent.kind"] {
        if let Some(value) = user_var(&vars, key) {
            if let Some(title) = title_case_label(value) {
                return Some(title);
            }
        }
    }
    for key in ["WEZTERM_PROG", "PROG"] {
        if let Some(value) = user_var(&vars, key) {
            if let Some(title) = title_case_command(value) {
                return Some(title);
            }
        }
    }

    command.and_then(title_case_command)
}

/// One drawable line of the expanded sidebar list.
///
/// Built by `TermWindow::sidebar_rows`. Flattening tabs and their panes into a
/// single sequence is what lets the scroll offset, the visible-row window and
/// the scrollbar all speak in the same units.
#[derive(Debug, Clone)]
pub(crate) enum SidebarRow {
    /// Header of a tab group; the tabs below it up to the next header are
    /// its members.
    GroupHeader {
        group_idx: usize,
        name: String,
        collapsed: bool,
        /// Agents in the group that are waiting on the user.
        waiting: usize,
    },
    Tab {
        tab_idx: usize,
        active: bool,
        title: String,
        metadata: Vec<String>,
        /// The git branch, when `sidebar_tab_metadata` shows it: drawn at the
        /// right of the second line rather than joined into it.
        branch: Option<String>,
        /// Panes in this tab. A count above one is what earns an expand
        /// chevron; single-pane tabs stay exactly as they were.
        pane_count: usize,
        expanded: bool,
    },
    /// A subagent at work inside the tab above it. Not clickable: it has no
    /// pane of its own.
    Subagent { label: String },
    Pane {
        pane_id: PaneId,
        active: bool,
        label: String,
        /// Marks a pane living on another host, so a local agent split off an
        /// SSH shell is visibly distinct from the shell it sits beside.
        is_remote: bool,
        /// The agent running in this pane, if any.
        ///
        /// The tab row speaks for one pane only (`pick_sidebar_agent_pane`), so
        /// without this an expanded four-way split showed a single ring and no
        /// way to tell which of its panes was the busy one.
        agent: Option<AgentPaneState>,
    },
}

/// A tab and its panes, gathered from the mux before row assembly.
pub(crate) struct SidebarTabInput {
    tab_idx: usize,
    active: bool,
    title: String,
    metadata: Vec<String>,
    branch: Option<String>,
    panes: Vec<SidebarRow>,
    /// Labels of the subagents working in the tab right now.
    subagents: Vec<String>,
}

/// Flatten tabs and their panes into the sidebar's row sequence.
///
/// Split out from `TermWindow::sidebar_rows` so the ordering, filtering and
/// expansion rules can be tested without a live window: everything above this
/// point is mux lookups, everything below is pure list assembly.
fn assemble_sidebar_rows(
    tabs: Vec<SidebarTabInput>,
    expanded_tabs: &HashSet<usize>,
    query: Option<&str>,
) -> Vec<SidebarRow> {
    let query = query.filter(|query| !query.is_empty());
    let mut rows = Vec::new();

    for tab in tabs {
        if let Some(query) = query {
            if !query_matches(&tab.title, &tab.metadata, query) {
                continue;
            }
        }
        push_sidebar_tab_rows(&mut rows, tab, expanded_tabs);
    }

    rows
}

fn push_sidebar_tab_rows(
    rows: &mut Vec<SidebarRow>,
    tab: SidebarTabInput,
    expanded_tabs: &HashSet<usize>,
) {
    // A tab matching the search keeps its pane children, so expanding a
    // filtered result still shows what is inside it. A single-pane tab is
    // never expandable: its one pane is what the tab row already describes.
    let pane_count = tab.panes.len();
    let expanded = pane_count > 1 && expanded_tabs.contains(&tab.tab_idx);

    rows.push(SidebarRow::Tab {
        tab_idx: tab.tab_idx,
        active: tab.active,
        title: tab.title,
        metadata: tab.metadata,
        branch: tab.branch,
        pane_count,
        expanded,
    });
    rows.extend(
        tab.subagents
            .into_iter()
            .map(|label| SidebarRow::Subagent { label }),
    );
    if expanded {
        rows.extend(tab.panes);
    }
}

/// The smallest scroll offset from which every remaining row fits into
/// `avail` pixels, rows being `heights` tall with `gap` between them.
fn sidebar_max_scroll_offset(heights: &[f32], avail: f32, gap: f32) -> usize {
    let mut used = 0.;
    for (idx, height) in heights.iter().enumerate().rev() {
        let needed = used + height + if used > 0. { gap } else { 0. };
        if needed > avail {
            return idx + 1;
        }
        used = needed;
    }
    0
}

/// How many rows fit into `avail` pixels starting at `offset`.
fn sidebar_rows_fitting(heights: &[f32], offset: usize, avail: f32, gap: f32) -> usize {
    let mut used = 0.;
    let mut count = 0;
    for height in heights.iter().skip(offset) {
        let needed = used + height + if used > 0. { gap } else { 0. };
        if needed > avail {
            break;
        }
        used = needed;
        count += 1;
    }
    count
}

/// A tab group, gathered before row assembly.
pub(crate) struct SidebarGroupInput {
    group_idx: usize,
    name: String,
    collapsed: bool,
    /// Shown even with no tabs in it: a group the user made.
    keep_when_empty: bool,
    /// Its tabs, by index, with whether an agent in each is waiting.
    tabs: Vec<(usize, bool)>,
}

/// The grouped form of [`assemble_sidebar_rows`]: a header per group, then
/// its tabs. A search shows only groups with a match and opens folded ones;
/// a tab no group has claimed yet is listed after them rather than hidden.
fn assemble_grouped_sidebar_rows(
    tabs: Vec<SidebarTabInput>,
    groups: Vec<SidebarGroupInput>,
    expanded_tabs: &HashSet<usize>,
    query: Option<&str>,
) -> Vec<SidebarRow> {
    let query = query.filter(|query| !query.is_empty());
    let matches = |tab: &SidebarTabInput| {
        query.map_or(true, |query| {
            query_matches(&tab.title, &tab.metadata, query)
        })
    };
    let mut by_idx: HashMap<usize, SidebarTabInput> =
        tabs.into_iter().map(|tab| (tab.tab_idx, tab)).collect();
    let mut rows = Vec::new();

    for group in groups {
        let waiting = group.tabs.iter().filter(|(_, waiting)| *waiting).count();
        let members: Vec<SidebarTabInput> = group
            .tabs
            .iter()
            .filter_map(|(idx, _)| by_idx.remove(idx))
            .filter(|tab| matches(tab))
            .collect();
        if members.is_empty() && (query.is_some() || !group.keep_when_empty) {
            continue;
        }
        rows.push(SidebarRow::GroupHeader {
            group_idx: group.group_idx,
            name: group.name,
            collapsed: group.collapsed,
            waiting,
        });
        if !group.collapsed || query.is_some() {
            for tab in members {
                push_sidebar_tab_rows(&mut rows, tab, expanded_tabs);
            }
        }
    }

    let mut rest: Vec<SidebarTabInput> = by_idx.into_values().collect();
    rest.sort_by_key(|tab| tab.tab_idx);
    for tab in rest.into_iter().filter(|tab| matches(tab)) {
        push_sidebar_tab_rows(&mut rows, tab, expanded_tabs);
    }
    rows
}

/// Case-insensitive substring match of `query` against a tab's title or any of
/// its metadata fields.
/// The note after the Agents header's count: a fresh feedback message, else
/// how many agents need you and whether every project is shown. `true` when
/// it is about agents needing you, which draws it in the attention colour.
fn agent_section_note(
    feedback: Option<&str>,
    attention_count: usize,
    view_all: bool,
) -> Option<(String, bool)> {
    if let Some(message) = feedback {
        return Some((message.to_string(), false));
    }
    let mut parts = vec![];
    if attention_count > 0 {
        parts.push(format!("{attention_count} need you"));
    }
    if view_all {
        parts.push("all projects".to_string());
    }
    (!parts.is_empty()).then(|| (parts.join(", "), attention_count > 0))
}

/// A tab row's second line, as its left and right parts. At the left, the
/// agent and its state (`Claude waiting`), or for a tab with no agent its
/// other metadata; at the right, the git branch. Nothing is joined with a
/// middle dot: the two parts are drawn apart.
///
/// An agent row with no branch keeps the first metadata line (the folder) at
/// the right, so it says where the agent works as it did before.
fn tab_subtitle(
    agent: Option<(&str, Option<&str>)>,
    metadata: &[String],
    branch: Option<&str>,
) -> (String, Option<String>) {
    let rest: Vec<&str> = metadata
        .iter()
        .map(String::as_str)
        .filter(|item| Some(*item) != branch)
        .collect();
    match agent {
        Some((kind, status)) => {
            let left = match status {
                Some(status) => format!("{kind} {status}"),
                None => kind.to_string(),
            };
            let right = branch.or_else(|| rest.first().copied());
            (left, right.map(str::to_string))
        }
        None => (rest.join(", "), branch.map(str::to_string)),
    }
}

/// `agent_ui.cache_cold_after_ms` as a duration, `None` when it is `0` (off).
fn cache_cold_after(ms: u64) -> Option<Duration> {
    (ms > 0).then(|| Duration::from_millis(ms))
}

/// How long a session has gone without a model request, when that is past
/// `after` and so its prompt cache has most likely expired. `None` while it
/// is warm, when the marker is off, or when the time of the last request is
/// unknown.
fn cache_cold_idle(
    last_turn_at: Option<SystemTime>,
    after: Option<Duration>,
    now: SystemTime,
) -> Option<Duration> {
    let idle = now.duration_since(last_turn_at?).ok()?;
    (idle >= after?).then_some(idle)
}

/// Short idle time for the cold-cache marker: `52m`, `1h`, `1h20`, `3d`.
fn cold_cache_label(idle: Duration) -> String {
    let minutes = idle.as_secs() / 60;
    match minutes {
        0..=59 => format!("{minutes}m"),
        60..=1439 => match minutes % 60 {
            0 => format!("{}h", minutes / 60),
            rest => format!("{}h{rest:02}", minutes / 60),
        },
        _ => format!("{}d", minutes / 1440),
    }
}

/// Line 2 with the cold-cache marker: the marker takes the right, and what
/// was there (the branch or folder, already decorated) moves to the end of
/// the left part so it is not lost.
fn with_cold_marker(
    left: String,
    right: Option<String>,
    idle: Duration,
) -> (String, Option<String>) {
    let left = match right {
        Some(right) if left.is_empty() => right,
        Some(right) => format!("{left}  {right}"),
        None => left,
    };
    (
        left,
        Some(format!("{SIDEBAR_COLD_GLYPH} {}", cold_cache_label(idle))),
    )
}

fn query_matches(title: &str, metadata: &[String], query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    let query = query.to_lowercase();
    title.to_lowercase().contains(&query)
        || metadata
            .iter()
            .any(|item| item.to_lowercase().contains(&query))
}

/// Whether a launch should be pulled back to this machine.
///
/// Split out from `TermWindow` so the policy is testable without a window: the
/// two inputs are the configured behavior and whether the active pane looks
/// like a session elsewhere.
fn agent_launch_forced_local(behavior: AgentRemoteBehavior, pane_looks_remote: bool) -> bool {
    matches!(behavior, AgentRemoteBehavior::ForceLocal) && pane_looks_remote
}

fn is_worktree_pane(pane: &Arc<dyn Pane>) -> bool {
    pane.copy_user_vars().contains_key("tgzterminal.worktree")
        || pane.get_title().trim() == "Worktree"
}

/// Whether a herd agent's name says anything a pane row does not already show.
///
/// `join_sessions_with_panes` falls back to the session id and pane detection
/// falls back to the model string or the vendor word, so those three are noise
/// on a row that already carries a vendor dot. Claude's `nameSource: "derived"`
/// slugs are filtered upstream, in `agent_herd::claude`, where the `ai-title`
/// that replaces them is readable.
fn herd_session_name(
    name: &str,
    session_id: Option<&str>,
    vendor_label: &str,
    model: Option<&str>,
) -> Option<String> {
    let name = name.trim();
    if name.is_empty()
        || Some(name) == session_id
        || name.eq_ignore_ascii_case(vendor_label)
        || Some(name) == model
    {
        return None;
    }
    Some(name.to_string())
}

fn clean_live_title(title: &str, fallback: &str, command: Option<&str>) -> Option<String> {
    let title = live_tab_title(title, fallback, command)?;
    let mut title = title.trim().to_string();
    if let Some(version_idx) = title.find(" v") {
        let next_is_digit = title[version_idx + 2..]
            .chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_digit());
        if next_is_digit {
            title.truncate(version_idx);
        }
    }

    let title = title.trim();
    if title.is_empty()
        || is_generic_shell_title(title, command)
        || looks_like_version_fragment(title)
    {
        None
    } else {
        Some(title.to_string())
    }
}

pub(crate) fn pane_working_dir(pane: &Arc<dyn Pane>) -> Option<PathBuf> {
    pane.get_current_working_dir(CachePolicy::AllowStale)
        .and_then(|url| url.to_file_path().ok())
}

/// The pane's directory as the program in it sees it. Unlike
/// [`pane_working_dir`], a shell inside WSL keeps its Linux path: on Windows,
/// `Url::to_file_path` turns `file://<host>/home/…` into a `\\<host>\home\…`
/// share that does not exist, and `file:///home/…` into nothing.
fn pane_native_cwd(pane: &Arc<dyn Pane>) -> Option<PathBuf> {
    crate::termwindow::composer::pane_cwd(pane).map(PathBuf::from)
}

/// Where to look for the project a pane's directory belongs to, as this
/// process can open it: a WSL pane's Linux path goes through the distro's
/// `\\wsl.localhost\` share.
fn pane_probe_dir(pane: &Arc<dyn Pane>, config: &config::ConfigHandle) -> Option<PathBuf> {
    let distro = cfg!(windows)
        .then(|| Mux::get().get_domain(pane.domain_id()))
        .flatten()
        .and_then(|domain| wsl_paths::distro_for_domain(domain.domain_name(), config));
    match distro {
        Some(distro) => {
            let cwd = pane_native_cwd(pane)?;
            let raw = cwd.to_string_lossy();
            if raw.starts_with('/') {
                wsl_paths::wsl_to_windows(&raw, &distro)
            } else {
                Some(cwd)
            }
        }
        None => pane_working_dir(pane),
    }
}

/// Encode a working directory the way Claude Code names its project folders.
///
/// This used to be a second, subtly wrong copy of the same mapping: it dashed
/// separators and colons but not **dots**, so a home directory like
/// `/Users/first.last` encoded to `-Users-first.last-…` and matched nothing,
/// silently disabling the Claude `Logs` action for every user with a dot in
/// their path. There is now one implementation, in [`claude`].
fn encode_claude_project_path(cwd: &Path) -> String {
    claude::encode_project_path(cwd)
}

fn resolve_claude_logs_path_under(home: &Path, cwd: &Path) -> Result<PathBuf, ClaudeLogsPathError> {
    claude::resolve_project_dir(home, cwd)
}

/// Flatten a color to an 8-bit-per-channel sRGB triple.
///
/// The overview renders into terminal cells, which take sRGB components, and
/// `parse_adapter_color` already stores config hex values componentwise, so this
/// is a plain scale rather than a gamma conversion.
#[allow(dead_code)]
fn srgb8(color: LinearRgba) -> (u8, u8, u8) {
    let to_u8 = |v: f32| (v.clamp(0., 1.) * 255.).round() as u8;
    (to_u8(color.0), to_u8(color.1), to_u8(color.2))
}

/// Translate pane-detection status into the herd overview's vocabulary.
///
/// `Exited` becomes `Done`: from the overview's point of view a finished agent
/// is a result you haven't collected yet, not an error.
fn herd_status_from_agent(status: AgentStatus) -> HerdStatus {
    match status {
        AgentStatus::Running | AgentStatus::Streaming => HerdStatus::Working,
        // `Blocked` is reserved for an agent held up on an approval it cannot
        // answer itself, which reaches us as a `blocked_reason`. All the pane
        // detector saw is a prompt on screen, which means the agent is done and
        // waiting on the human -- rendering that as "needs approval" invented an
        // permission request that was never made.
        AgentStatus::WaitingForInput => HerdStatus::Idle,
        AgentStatus::Idle => HerdStatus::Idle,
        AgentStatus::Exited => HerdStatus::Done,
        AgentStatus::Unknown => HerdStatus::Unknown,
    }
}

/// Every pid in this pane's foreground process tree.
///
/// This is what lets an agent discovered on disk be matched to the pane that
/// owns it: the agent's own pid is somewhere in this set, usually below a shell
/// or a `node` wrapper rather than being the process-group leader itself.
///
/// `AllowStale` is deliberate — a fresh process walk must never happen on a
/// per-frame path.
#[allow(dead_code)]
fn foreground_process_pids(pane: &Arc<dyn Pane>) -> HashSet<u32> {
    fn flatten(info: &procinfo::LocalProcessInfo, pids: &mut HashSet<u32>) {
        pids.insert(info.pid);
        for child in info.children.values() {
            flatten(child, pids);
        }
    }

    let mut pids = HashSet::new();
    if let Some(info) = pane.get_foreground_process_info(CachePolicy::AllowStale) {
        flatten(&info, &mut pids);
    }
    pids
}

fn user_var<'a>(vars: &'a HashMap<String, String>, key: &str) -> Option<&'a str> {
    vars.get(key)
        .or_else(|| vars.get(&key.replace('.', "_")))
        .map(String::as_str)
        .filter(|value| !value.trim().is_empty())
}

fn truthy_agent_var(vars: &HashMap<String, String>, key: &str) -> bool {
    user_var(vars, key)
        .map(|value| {
            matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "yes" | "on"
            )
        })
        .unwrap_or(false)
}

/// Control actions (Resume / Attach / Details) require **both** an explicit
/// opt-in **and** trusted evidence.
///
/// This was previously an OR, which meant trusted evidence alone unlocked
/// process-spawning actions even with `enable_control_actions = false` — the
/// opposite of the documented model, and strictly looser than the default the
/// config comment promises. The per-pane `agent.enable_control_actions` var acts
/// as the opt-in for a single pane, not as a bypass of the evidence check.
fn agent_control_actions_allowed(
    config_enabled: bool,
    trusted_controls: bool,
    vars: &HashMap<String, String>,
) -> bool {
    let opted_in = config_enabled || truthy_agent_var(vars, "agent.enable_control_actions");
    opted_in && trusted_controls
}

#[derive(Clone, Debug, Default)]
struct AgentActionTemplateValues {
    session_id: Option<String>,
    cwd: Option<PathBuf>,
    home: Option<PathBuf>,
    attach_url: Option<String>,
}

impl AgentActionTemplateValues {
    fn from_vars(vars: &HashMap<String, String>, cwd: Option<&Path>) -> Self {
        Self {
            session_id: user_var(vars, "agent.session_id")
                .or_else(|| user_var(vars, "agent.session"))
                .map(ToString::to_string),
            cwd: cwd.map(Path::to_path_buf),
            home: dirs_next::home_dir(),
            attach_url: user_var(vars, "agent.attach_url")
                .or_else(|| user_var(vars, "agent.attach"))
                .map(ToString::to_string),
        }
    }

    fn from_agent(agent: &AgentPaneState) -> Self {
        Self {
            session_id: agent.session_id.clone(),
            cwd: agent.cwd.clone(),
            home: dirs_next::home_dir(),
            attach_url: agent.attach_url.clone(),
        }
    }

    fn value(&self, name: &str) -> Option<String> {
        match name {
            "session_id" => self.session_id.clone(),
            "cwd" => self
                .cwd
                .as_ref()
                .map(|path| path.to_string_lossy().to_string()),
            "home" => self
                .home
                .as_ref()
                .map(|path| path.to_string_lossy().to_string()),
            "attach_url" => self.attach_url.clone(),
            "claude_project_path" => self
                .cwd
                .as_ref()
                .map(|path| encode_claude_project_path(path)),
            _ => None,
        }
    }
}

fn expand_agent_action_template(
    template: &str,
    values: &AgentActionTemplateValues,
) -> Option<String> {
    let mut output = String::new();
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        output.push_str(&rest[..start]);
        let after_start = &rest[start + 1..];
        let end = after_start.find('}')?;
        let name = &after_start[..end];
        output.push_str(&values.value(name)?);
        rest = &after_start[end + 1..];
    }
    if rest.contains('}') {
        return None;
    }
    output.push_str(rest);
    Some(output)
}

/// Pure half of `TermWindow::sidebar_leave_collapses`: the pointer was last
/// seen at `last_x`; `retain_w` is the open sidebar's width plus slop.
fn sidebar_leave_collapses(
    last_x: Option<isize>,
    window_w: isize,
    border_left: isize,
    border_right: isize,
    retain_w: isize,
    position: SidebarPosition,
) -> bool {
    let Some(x) = last_x else {
        return true;
    };
    match position {
        SidebarPosition::Left => x > border_left + retain_w,
        SidebarPosition::Right => x < window_w - border_right - retain_w,
    }
}

/// `command` with its `{...}` placeholders filled in, or `None` when one of
/// them has no value.
fn expand_agent_command(
    command: Option<&Vec<String>>,
    values: &AgentActionTemplateValues,
) -> Option<Vec<String>> {
    let command = command?;
    if command.is_empty() {
        return None;
    }
    command
        .iter()
        .map(|arg| expand_agent_action_template(arg, values))
        .collect()
}

fn resolve_agent_command(
    command: Option<&Vec<String>>,
    values: &AgentActionTemplateValues,
) -> Option<Vec<String>> {
    let argv = expand_agent_command(command, values)?;
    // Absolute path, not the bare name: see `resolve_command_path`.
    let program = resolve_command_path(argv.first()?)?;
    spawnable_argv(&program, argv)
}

/// The resume command template that applies to `values`.
fn agent_resume_template<'a>(
    adapter: &'a AgentAdapterConfig,
    values: &AgentActionTemplateValues,
) -> Option<&'a Vec<String>> {
    if values.session_id.is_some() {
        adapter.resume_command.as_ref()
    } else {
        adapter.resume_latest_command.as_ref()
    }
}

/// Host-only form, kept for the template tests; runtime callers use the
/// `TermWindow::resolve_agent_*_anywhere` methods, which also look in WSL.
#[cfg(test)]
fn resolve_agent_resume_command(
    adapter: &AgentAdapterConfig,
    values: &AgentActionTemplateValues,
) -> Option<Vec<String>> {
    resolve_agent_command(agent_resume_template(adapter, values), values)
}

/// Host-only form, kept for the template tests; runtime callers use the
/// `TermWindow::resolve_agent_*_anywhere` methods, which also look in WSL.
#[cfg(test)]
fn resolve_agent_attach_command(
    adapter: &AgentAdapterConfig,
    values: &AgentActionTemplateValues,
) -> Option<Vec<String>> {
    resolve_agent_command(adapter.attach_command.as_ref(), values)
}

fn expand_agent_detail_path(template: &str, values: &AgentActionTemplateValues) -> Option<PathBuf> {
    let expanded = expand_agent_action_template(template, values)?;
    if let Some(stripped) = expanded.strip_prefix("~/") {
        return values.home.as_ref().map(|home| home.join(stripped));
    }
    Some(PathBuf::from(expanded))
}

fn resolve_agent_detail_path(
    adapter_id: Option<&str>,
    adapter: &AgentAdapterConfig,
    values: &AgentActionTemplateValues,
) -> Option<PathBuf> {
    for template in adapter.detail_paths.as_deref().unwrap_or_default() {
        if adapter_id == Some("claude")
            && template == "{home}/.claude/projects/{claude_project_path}"
        {
            let (Some(home), Some(cwd)) = (&values.home, &values.cwd) else {
                continue;
            };
            if let Ok(path) = resolve_claude_logs_path_under(home, cwd) {
                return Some(path);
            }
            continue;
        }
        let Some(path) = expand_agent_detail_path(template, values) else {
            continue;
        };
        if !path.exists() {
            continue;
        }
        let path = path.canonicalize().ok().unwrap_or(path);
        if adapter_id == Some("claude") {
            let Some(home) = &values.home else {
                continue;
            };
            let projects_root = home.join(".claude").join("projects");
            let Ok(root) = projects_root.canonicalize() else {
                continue;
            };
            if !path.starts_with(root) || !path.is_dir() {
                continue;
            }
        }
        return Some(path);
    }
    None
}

fn agent_detail_button_label(
    adapter_id: Option<&str>,
    adapter: Option<&AgentAdapterConfig>,
) -> &'static str {
    if adapter_id == Some("claude") {
        return "Logs";
    }
    let only_logs = adapter
        .and_then(|adapter| adapter.detail_paths.as_deref())
        .map(|paths| {
            !paths.is_empty()
                && paths
                    .iter()
                    .all(|path| path.to_ascii_lowercase().contains("log"))
        })
        .unwrap_or(false);
    if only_logs {
        "Logs"
    } else {
        "Details"
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum AgentKind {
    Claude,
    Codex,
    Gemini,
    OpenCode,
    Copilot,
    Cursor,
    Amp,
    Antigravity,
    Unknown(String),
}

impl AgentKind {
    /// Whether this is the catch-all `Unknown` variant (a real detected agent
    /// kind is anything else).
    fn is_unknown(&self) -> bool {
        matches!(self, AgentKind::Unknown(_))
    }

    fn from_adapter_id(id: &str) -> Option<Self> {
        match id {
            "claude" => Some(Self::Claude),
            "codex" => Some(Self::Codex),
            "gemini" => Some(Self::Gemini),
            "opencode" => Some(Self::OpenCode),
            "copilot" => Some(Self::Copilot),
            "cursor" => Some(Self::Cursor),
            "amp" => Some(Self::Amp),
            "antigravity" => Some(Self::Antigravity),
            _ => None,
        }
    }

    fn from_hint(hint: &str) -> Option<Self> {
        let lower = basename(hint).to_ascii_lowercase();
        built_in_agent_adapters().iter().find_map(|(id, adapter)| {
            adapter
                .process_names
                .iter()
                .any(|process| basename(process).eq_ignore_ascii_case(&lower))
                .then(|| {
                    Self::from_adapter_id(id)
                        .unwrap_or_else(|| Self::Unknown(adapter_label(adapter, id)))
                })
        })
    }

    /// Like [`from_hint`] but also checks `merged_adapters` so user-configured
    /// adapters are recognized in the explicit `agent.kind` user-var path.
    fn from_hint_with_adapters(
        hint: &str,
        merged_adapters: &[(String, AgentAdapterConfig)],
    ) -> Option<Self> {
        let lower = basename(hint).to_ascii_lowercase();
        merged_adapters.iter().find_map(|(id, adapter)| {
            adapter
                .process_names
                .iter()
                .any(|process| basename(process).eq_ignore_ascii_case(&lower))
                .then(|| {
                    Self::from_adapter_id(id)
                        .unwrap_or_else(|| Self::Unknown(adapter_label(adapter, id)))
                })
        })
    }

    fn from_user_var(hint: &str) -> Self {
        Self::from_hint(hint).unwrap_or_else(|| Self::Unknown(hint.trim().to_string()))
    }

    fn label(&self) -> &str {
        match self {
            Self::Claude => "Claude",
            Self::Codex => "Codex",
            Self::Gemini => "Gemini",
            Self::OpenCode => "OpenCode",
            Self::Copilot => "Copilot",
            Self::Cursor => "Cursor",
            Self::Amp => "Amp",
            Self::Antigravity => "Antigravity",
            Self::Unknown(value) => value.as_str(),
        }
    }

    fn config_key(&self) -> Option<&'static str> {
        match self {
            Self::Claude => Some("claude"),
            Self::Codex => Some("codex"),
            Self::Gemini => Some("gemini"),
            Self::OpenCode => Some("opencode"),
            Self::Copilot => Some("copilot"),
            Self::Cursor => Some("cursor"),
            Self::Amp => Some("amp"),
            Self::Antigravity => Some("antigravity"),
            Self::Unknown(_) => None,
        }
    }
}

fn adapter_label(adapter: &AgentAdapterConfig, id: &str) -> String {
    adapter
        .label
        .as_deref()
        .filter(|label| !label.trim().is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| title_case_label(id).unwrap_or_else(|| id.to_string()))
}

fn adapter_short_label(adapter: Option<&AgentAdapterConfig>, kind: &AgentKind) -> String {
    adapter
        .and_then(|adapter| adapter.short_label.as_deref())
        .filter(|label| !label.trim().is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| match kind {
            AgentKind::Claude => "Cl".to_string(),
            AgentKind::Codex => "Cx".to_string(),
            AgentKind::Gemini => "G".to_string(),
            AgentKind::OpenCode => "Oc".to_string(),
            AgentKind::Copilot => "Cp".to_string(),
            AgentKind::Cursor => "Cu".to_string(),
            AgentKind::Amp => "A".to_string(),
            AgentKind::Antigravity => "Ag".to_string(),
            AgentKind::Unknown(value) => compact_label(value, "Ag"),
        })
}

fn parse_adapter_color(value: &str) -> Option<LinearRgba> {
    let hex = value.trim().strip_prefix('#').unwrap_or(value.trim());
    if hex.len() != 6 || !hex.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()? as f32 / 255.;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()? as f32 / 255.;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()? as f32 / 255.;
    Some(LinearRgba(r, g, b, 1.0))
}

fn adapter_color(adapter: Option<&AgentAdapterConfig>, kind: &AgentKind) -> LinearRgba {
    if let Some(color) = adapter
        .and_then(|adapter| adapter.color.as_deref())
        .and_then(parse_adapter_color)
    {
        return color;
    }
    match kind {
        AgentKind::Claude => LinearRgba(0.86, 0.48, 0.32, 1.0),
        AgentKind::Codex => LinearRgba(0.24, 0.64, 0.48, 1.0),
        AgentKind::Gemini => LinearRgba(0.28, 0.52, 0.92, 1.0),
        AgentKind::OpenCode => LinearRgba(0.22, 0.66, 0.70, 1.0),
        AgentKind::Copilot => LinearRgba(0.34, 0.66, 0.38, 1.0),
        AgentKind::Cursor => LinearRgba(0.44, 0.42, 0.82, 1.0),
        AgentKind::Amp => LinearRgba(0.74, 0.36, 0.68, 1.0),
        AgentKind::Antigravity => LinearRgba(0.61, 0.49, 1.0, 1.0),
        AgentKind::Unknown(_) => LinearRgba(0.58, 0.50, 0.82, 1.0),
    }
}

fn merge_agent_adapter_config(
    base: &AgentAdapterConfig,
    configured: &AgentAdapterConfig,
) -> AgentAdapterConfig {
    AgentAdapterConfig {
        enabled: configured.enabled,
        label: configured.label.clone().or_else(|| base.label.clone()),
        short_label: configured
            .short_label
            .clone()
            .or_else(|| base.short_label.clone()),
        color: configured.color.clone().or_else(|| base.color.clone()),
        process_names: if configured.process_names.is_empty() {
            base.process_names.clone()
        } else {
            configured.process_names.clone()
        },
        title_patterns: if configured.title_patterns.is_empty() {
            base.title_patterns.clone()
        } else {
            configured.title_patterns.clone()
        },
        visible_patterns: if configured.visible_patterns.is_empty() {
            base.visible_patterns.clone()
        } else {
            configured.visible_patterns.clone()
        },
        running_patterns: if configured.running_patterns.is_empty() {
            base.running_patterns.clone()
        } else {
            configured.running_patterns.clone()
        },
        waiting_patterns: if configured.waiting_patterns.is_empty() {
            base.waiting_patterns.clone()
        } else {
            configured.waiting_patterns.clone()
        },
        // Merge pattern-style: a user override wins outright, so a user who
        // names the key at all (true or false) takes control of the behavior.
        waiting_when_quiet: configured.waiting_when_quiet || base.waiting_when_quiet,
        chrome_patterns: if configured.chrome_patterns.is_empty() {
            base.chrome_patterns.clone()
        } else {
            configured.chrome_patterns.clone()
        },
        strip_patterns: if configured.strip_patterns.is_empty() {
            base.strip_patterns.clone()
        } else {
            configured.strip_patterns.clone()
        },
        model_patterns: if configured.model_patterns.is_empty() {
            base.model_patterns.clone()
        } else {
            configured.model_patterns.clone()
        },
        resume_command: configured
            .resume_command
            .clone()
            .or_else(|| base.resume_command.clone()),
        resume_latest_command: configured
            .resume_latest_command
            .clone()
            .or_else(|| base.resume_latest_command.clone()),
        attach_command: configured
            .attach_command
            .clone()
            .or_else(|| base.attach_command.clone()),
        detail_paths: configured
            .detail_paths
            .clone()
            .or_else(|| base.detail_paths.clone()),
        launch_command: configured
            .launch_command
            .clone()
            .or_else(|| base.launch_command.clone()),
        launch_domain: configured
            .launch_domain
            .clone()
            .or_else(|| base.launch_domain.clone()),
        tab_title: configured
            .tab_title
            .clone()
            .or_else(|| base.tab_title.clone()),
    }
}

/// Shells present on this machine, as `(label, argv)`.
///
/// WezTerm ships an empty `launch_menu` on every platform, so without this the
/// new-tab dropdown would have nothing to offer but domains.
fn discovered_shells() -> Vec<(String, Vec<String>)> {
    let mut shells = Vec::new();
    let mut seen = HashSet::new();
    let mut push = |label: &str, argv: Vec<String>, shells: &mut Vec<(String, Vec<String>)>| {
        if seen.insert(argv.clone()) {
            shells.push((label.to_string(), argv));
        }
    };

    #[cfg(windows)]
    {
        // Friendly names rather than executable names: this list is read by
        // people, not shells.
        for (label, program) in [
            ("PowerShell", "powershell.exe"),
            ("PowerShell 7", "pwsh.exe"),
            ("Command Prompt", "cmd.exe"),
        ] {
            if command_exists_on_path(program) {
                push(label, vec![program.to_string()], &mut shells);
            }
        }
        if let Some(bash) = find_git_bash() {
            push(
                "Git Bash",
                vec![bash.to_string_lossy().into_owned()],
                &mut shells,
            );
        }
    }

    #[cfg(unix)]
    {
        // /etc/shells is the system's own list of login shells; anything in it
        // is by definition intended to be used interactively.
        let listed = fs::read_to_string("/etc/shells").unwrap_or_default();
        for line in listed.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let path = Path::new(line);
            if !path_is_executable(path) {
                continue;
            }
            let label = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| line.to_string());
            push(&label, vec![line.to_string()], &mut shells);
        }
    }

    shells
}

/// One row in a sidebar dropdown. `dot_color` and `checkbox` are mutually
/// exclusive leading markers; a row with neither is plain text.
pub(crate) struct SidebarDropdownRow {
    pub(crate) label: String,
    pub(crate) dot_color: Option<LinearRgba>,
    pub(crate) checkbox: Option<bool>,
    /// Draw a separator band above this row.
    pub(crate) divider_above: bool,
    /// Indent this row under the item above it, e.g. a launch-target row
    /// nested under its agent.
    pub(crate) indent: bool,
    /// Draw a trailing `>` chevron, marking a row that expands into a
    /// submenu rather than acting immediately.
    pub(crate) trailing_chevron: bool,
    /// Right-aligned text in the meta colour after the label, e.g. the key
    /// bound to the row's action. The label gives way to it.
    pub(crate) trailing_hint: Option<String>,
    /// What a usage popup row draws beyond its label: a header weight,
    /// right-aligned value columns, and its quota bar, bar graph, chart or
    /// span buttons. Columns, a gauge or buttons take the right of the row
    /// and the label gives way; a chart makes the row taller.
    pub(crate) widget: Option<crate::termwindow::tgz_usage_menu::UsageLine>,
    /// A line for reading only: no hover or press highlight.
    pub(crate) inert: bool,
    pub(crate) item_type: UIItemType,
}

/// One row of a sidebar context menu, before it is given geometry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SidebarContextRow {
    pub(crate) action: SidebarContextAction,
    pub(crate) label: &'static str,
    pub(crate) divider_above: bool,
    /// `Some` for a setting that is on or off rather than a command.
    pub(crate) checkbox: Option<bool>,
    /// The row opens a further menu instead of acting.
    pub(crate) opens_submenu: bool,
}

/// The rows of the context menu for `kind`.
///
/// Order is the same in every menu: what you can do with the object first,
/// ways to go elsewhere next, and the rows that close things last under a
/// divider, where a slip of the pointer is least likely to land. A row that
/// could do nothing (close the tabs above the first tab) is left out.
pub(crate) fn sidebar_context_menu_rows(
    kind: SidebarContextMenuKind,
    tab_count: usize,
    all_projects: bool,
    collapsed: bool,
) -> Vec<SidebarContextRow> {
    let row = |action, label| SidebarContextRow {
        action,
        label,
        divider_above: false,
        checkbox: None,
        opens_submenu: false,
    };
    match kind {
        SidebarContextMenuKind::Tab { tab_idx } => {
            if tab_idx >= tab_count {
                return Vec::new();
            }
            let mut rows = vec![
                SidebarContextRow {
                    opens_submenu: true,
                    ..row(SidebarContextAction::CopyMenu, "Copy")
                },
                row(SidebarContextAction::TabNavigator, "Tab Navigator\u{2026}"),
                row(SidebarContextAction::TabColor, "Tab colour\u{2026}"),
                row(SidebarContextAction::TabTextColor, "Text colour\u{2026}"),
                SidebarContextRow {
                    divider_above: true,
                    ..row(SidebarContextAction::CloseTab, "Close Tab")
                },
            ];
            if tab_idx > 0 {
                rows.push(row(
                    SidebarContextAction::CloseTabsAbove,
                    "Close Tabs Above",
                ));
            }
            if tab_idx + 1 < tab_count {
                rows.push(row(
                    SidebarContextAction::CloseTabsBelow,
                    "Close Tabs Below",
                ));
            }
            if tab_count > 1 {
                rows.push(row(
                    SidebarContextAction::CloseOtherTabs,
                    "Close Other Tabs",
                ));
            }
            rows
        }
        SidebarContextMenuKind::Sidebar => vec![
            row(
                SidebarContextAction::CustomizeFooter,
                "Customize buttons\u{2026}",
            ),
            row(SidebarContextAction::ShowSettings, "Settings\u{2026}"),
        ],
        // Its rows are the buttons not placed yet, which only the window
        // knows; see `paint_sidebar_context_menu`.
        SidebarContextMenuKind::FooterAdd => Vec::new(),
        // Group menus name groups, which only the window knows; see
        // `paint_sidebar_context_menu` here too.
        SidebarContextMenuKind::Group { .. } | SidebarContextMenuKind::MoveToGroup { .. } => {
            Vec::new()
        }
        SidebarContextMenuKind::FooterItem(_) => {
            vec![row(SidebarContextAction::RemoveFooterItem, "Remove button")]
        }
        SidebarContextMenuKind::PaneLayouts => {
            let mut rows = vec![row(SidebarContextAction::BalancePanes, "Balance panes")];
            rows.extend(
                config::keyassignment::PaneLayout::ALL
                    .iter()
                    .enumerate()
                    .map(|(idx, layout)| SidebarContextRow {
                        divider_above: idx == 0,
                        ..row(
                            SidebarContextAction::ApplyPaneLayout(*layout),
                            layout.label(),
                        )
                    }),
            );
            rows
        }
        SidebarContextMenuKind::AgentSection => vec![
            SidebarContextRow {
                checkbox: Some(all_projects),
                ..row(SidebarContextAction::ToggleHerdView, "Show all projects")
            },
            SidebarContextRow {
                checkbox: Some(collapsed),
                ..row(
                    SidebarContextAction::ToggleAgentSectionCollapsed,
                    "Collapse section",
                )
            },
        ],
    }
}

/// How many ordinary row heights a dropdown row takes: one, unless it holds
/// a chart.
fn dropdown_row_height_rows(row: &SidebarDropdownRow) -> usize {
    row.widget
        .as_ref()
        .map_or(1, |widget| widget.height_rows())
        .max(1)
}

/// Walk up from `start` to the nearest directory containing one of `markers`.
///
/// Returns `None` when no marker is found before the filesystem root. The depth
/// cap is a cheap guard against pathological symlink/mount layouts; real trees
/// are nowhere near it.
fn nearest_project_root(start: &Path, markers: &[String]) -> Option<PathBuf> {
    const MAX_DEPTH: usize = 64;

    if markers.is_empty() {
        return None;
    }
    let mut dir = Some(start);
    for _ in 0..MAX_DEPTH {
        let current = dir?;
        for marker in markers {
            let marker = marker.trim();
            // A blank or path-shaped marker would let a config typo escape the
            // walk (e.g. "../x"); only plain directory entry names are valid.
            if marker.is_empty() || Path::new(marker).components().count() != 1 {
                continue;
            }
            if current.join(marker).exists() {
                return Some(current.to_path_buf());
            }
        }
        dir = current.parent();
    }
    None
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum AgentStatus {
    Unknown,
    Idle,
    Running,
    WaitingForInput,
    Streaming,
    Exited,
}

impl AgentStatus {
    fn from_hint(hint: Option<&str>) -> Self {
        let Some(hint) = hint else {
            return Self::Unknown;
        };
        match hint.trim().to_ascii_lowercase().as_str() {
            "idle" => Self::Idle,
            "running" | "busy" | "working" => Self::Running,
            "waiting" | "waiting_for_input" | "waiting-for-input" | "input" => {
                Self::WaitingForInput
            }
            "streaming" | "responding" => Self::Streaming,
            "exited" | "exit" | "dead" => Self::Exited,
            _ => Self::Unknown,
        }
    }

    fn label(&self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::Idle => "idle",
            Self::Running => "running",
            Self::WaitingForInput => "waiting",
            Self::Streaming => "streaming",
            Self::Exited => "exited",
        }
    }
}

#[derive(Clone, Debug, Default)]
struct AgentActions {
    interrupt: bool,
    copy_summary: bool,
    attach: bool,
    resume: bool,
    open_logs: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct AgentPaneState {
    adapter_id: Option<String>,
    kind: AgentKind,
    /// What identified this agent. Carried on the state so the cache can decide
    /// whether the identity may be reused, and whether its trust bit still holds.
    evidence: AgentEvidence,
    trusted_controls: bool,
    status: AgentStatus,
    model: Option<String>,
    session_id: Option<String>,
    attach_url: Option<String>,
    cwd: Option<PathBuf>,
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
    cost: Option<String>,
    activity: Option<HerdActivity>,
    actions: AgentActions,
    /// `status` is the program's own OSC 7501 report rather than a reading
    /// of the screen.
    program_reported: bool,
}

/// Narrow the herd to the active pane's project.
///
/// The disk scan sweeps every vendor store under `$HOME`, so without this the
/// section lists agents from unrelated checkouts. `group_by_project` already
/// falls back to the full list when there is no project context, which is what
/// we want: an empty section would just look broken.
fn scope_herd_agents_to_project(
    agents: Vec<HerdAgent>,
    current_project: Option<&Path>,
) -> Vec<HerdAgent> {
    group_by_project(agents, HerdView::CurrentProject, current_project)
        .into_iter()
        .flat_map(|group| group.agents)
        .collect()
}

/// Whether a disk-scanned session's vendor is still enabled in config.
///
/// Unknown ids default to enabled: a vendor with no adapter entry is not the
/// same as one the user turned off.
fn vendor_session_adapter_enabled(
    adapters: &config::AgentAdaptersConfig,
    vendor: &AgentVendor,
) -> bool {
    adapters
        .get(&vendor.label().to_ascii_lowercase())
        .map(|adapter| adapter.enabled)
        .unwrap_or(true)
}

/// Marker directories that prove an agent CLI has run under a home directory.
///
/// Used to pick real user homes out of a distro's `/home` without shelling into
/// it. Cheap: one `exists` per marker until the first hit.
const AGENT_HOME_MARKERS: [&str; 6] = [
    ".claude",
    ".codex",
    ".copilot",
    ".gemini",
    ".config/opencode",
    ".local/share/opencode",
];

fn looks_like_an_agent_home(dir: &Path) -> bool {
    AGENT_HOME_MARKERS
        .iter()
        .any(|marker| dir.join(marker).exists())
}

/// Home directories the agent scans should read session files from.
///
/// Always this machine's own home. On Windows also one per configured WSL
/// distro: the agent CLIs are normally installed *inside* the distro and write
/// their session files to the distro's home, so a Windows-home-only scan finds
/// nothing at all and every herd row falls back to the vendor's name.
///
/// Does filesystem work (it probes for agent marker directories), so this runs
/// on the scan worker, never on the paint path.
///
/// `distros` is `(distribution, configured username)` pairs, captured from
/// config on the GUI thread. A configured username is used directly; otherwise
/// the distro's `/home` is listed and every child that looks like an agent home
/// is taken, which covers the ordinary single-user distro without a `wsl.exe`
/// subprocess.
pub(crate) fn agent_session_roots(
    home: PathBuf,
    distros: &[(String, Option<String>)],
) -> Vec<SessionRoot> {
    let mut roots = vec![SessionRoot::host(home)];
    // The UNC form only resolves on Windows; elsewhere this would stat paths
    // that cannot exist, so the host home is the whole answer.
    if !cfg!(windows) {
        return roots;
    }
    let mut seen = HashSet::new();
    for (distro, user) in distros {
        if distro.is_empty() {
            continue;
        }
        if let Some(user) = user {
            // An explicitly configured user is the answer; do not also guess.
            if let Some(path) = wsl_paths::wsl_home(distro, user) {
                if seen.insert(path.clone()) && path.is_dir() {
                    roots.push(SessionRoot::wsl(path, distro));
                }
            }
            continue;
        }
        let home_base = wsl_paths::wsl_home_base(distro);
        let root_home = wsl_paths::wsl_root_home(distro);
        for path in wsl_agent_homes(home_base.as_deref(), root_home.as_deref()) {
            if seen.insert(path.clone()) {
                roots.push(SessionRoot::wsl(path, distro));
            }
        }
    }
    roots
}

/// Home directories inside one distro that an agent CLI has actually run under.
///
/// Split out from [`agent_session_roots`] so it can be exercised against a real
/// directory tree on any platform: it takes already-resolved local paths and
/// never constructs a UNC itself.
///
/// `/root` is probed alongside the children of `/home` because a distro whose
/// default user is root keeps its agent state there, and `/root` is not a child
/// of `/home`.
fn wsl_agent_homes(home_base: Option<&Path>, root_home: Option<&Path>) -> Vec<PathBuf> {
    let mut found = Vec::new();
    if let Some(root_home) = root_home {
        if root_home.is_dir() && looks_like_an_agent_home(root_home) {
            found.push(root_home.to_path_buf());
        }
    }
    let Some(base) = home_base else {
        return found;
    };
    // No `/home` (or an unreachable share) is ordinary, not an error. Note
    // that reading a stopped distro's share does not fail -- it boots the
    // distro -- which is why callers only pass distros that are running (see
    // `wsl_distro_specs`).
    let Ok(entries) = std::fs::read_dir(base) else {
        return found;
    };
    let mut homes: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir() && looks_like_an_agent_home(path))
        .collect();
    // `read_dir` order is filesystem-defined; sort so the scan order, and so any
    // log or test that depends on it, is stable.
    homes.sort();
    found.extend(homes);
    found
}

/// The agent sessions running in this window, in tab order, as the snapshot
/// records them.
///
/// Takes the **unscoped** herd list: project scoping is a display filter, and
/// snapshotting after it would silently forget every agent outside the active
/// pane's project. Only pane-bound agents count — a pane-bound agent is by
/// construction a pane of this window, whereas a detached row came from the
/// machine-wide disk scan and may belong to anyone.
///
/// `pane_distro` names the WSL distro a pane runs in. It fills in the distro
/// of an agent the herd could not tie to a session file inside the distro:
/// such a row is stamped as this machine's, and without the distro its Linux
/// cwd and session id were resumed on Windows, where neither exists.
fn window_agent_sessions(
    agents: &[HerdAgent],
    pane_distro: impl Fn(PaneId) -> Option<String>,
) -> Vec<(PaneId, SnapshotSession)> {
    let mut seen = HashSet::new();
    agents
        .iter()
        .filter_map(|agent| {
            let pane_id = agent.pane_id?;
            let session_id = agent.session_id.clone()?;
            let cwd = agent.cwd.clone()?;
            Some((
                pane_id,
                SnapshotSession {
                    adapter_id: agent.provider.clone(),
                    session_id,
                    cwd,
                    label: Some(agent.name.clone()),
                    distro: agent
                        .origin
                        .distro()
                        .map(str::to_string)
                        .or_else(|| pane_distro(pane_id)),
                    domain: None,
                },
            ))
        })
        .filter(|(_, session)| {
            seen.insert((session.adapter_id.clone(), session.session_id.clone()))
        })
        .collect()
}

/// Share of a split taken by its first side, as `SplitSize::Percent` reads it:
/// a percentage of the whole pane, divider included.
fn split_first_percent(first_cells: usize, second_cells: usize) -> u8 {
    let total = first_cells + second_cells + 1;
    let percent = (first_cells * 100 + total / 2) / total;
    tgz_last_session::clamp_split_percent(percent.min(100) as u8)
}

/// A tab's mux pane tree as a [`LayoutTree`] of pane ids.
fn pane_layout_tree(node: &mux::tab::PaneNode) -> Option<LayoutTree<PaneId>> {
    use mux::tab::PaneNode;
    match node {
        PaneNode::Empty => None,
        PaneNode::Leaf(entry) => Some(LayoutTree::Leaf(entry.pane_id)),
        PaneNode::Split { left, right, node } => {
            let (direction, first, second) = match node.direction {
                SplitDirection::Horizontal => {
                    (SnapshotSplit::Horizontal, node.first.cols, node.second.cols)
                }
                SplitDirection::Vertical => {
                    (SnapshotSplit::Vertical, node.first.rows, node.second.rows)
                }
            };
            match (pane_layout_tree(left), pane_layout_tree(right)) {
                (Some(first_tree), Some(second_tree)) => Some(LayoutTree::Split {
                    direction,
                    first_percent: split_first_percent(first, second),
                    first: Box::new(first_tree),
                    second: Box::new(second_tree),
                }),
                (Some(only), None) | (None, Some(only)) => Some(only),
                (None, None) => None,
            }
        }
    }
}

/// What this window persists for "Reopen last window": its restorable agent
/// sessions, grouped by tab, with each tab's splits.
///
/// `tab_panes` lists every tab's panes in tab order. `tree_for(tab_idx)` is
/// asked only for a tab holding two or more recorded agents, so the common
/// one-agent-per-tab window costs no pane-tree walk on the paint path. Panes
/// that hold no recorded agent -- a shell beside an agent -- are pruned from
/// the tree and their splits collapse. Sessions come out in spawn order: tab
/// by tab, and within a tab in tree order.
fn window_agent_layout(
    recorded: Vec<(PaneId, SnapshotSession)>,
    tab_panes: &[Vec<PaneId>],
    mut tree_for: impl FnMut(usize) -> Option<LayoutTree<PaneId>>,
) -> WindowAgents {
    fn place(
        by_pane: &mut HashMap<PaneId, SnapshotSession>,
        agents: &mut WindowAgents,
        pane: PaneId,
    ) -> Option<usize> {
        let session = by_pane.remove(&pane)?;
        agents.sessions.push(session);
        Some(agents.sessions.len() - 1)
    }

    // First claim on a pane wins, matching the session dedupe above it.
    let mut by_pane: HashMap<PaneId, SnapshotSession> = HashMap::new();
    for (pane, session) in recorded {
        by_pane.entry(pane).or_insert(session);
    }
    let mut agents = WindowAgents::default();

    for (tab_idx, panes) in tab_panes.iter().enumerate() {
        let bound: Vec<PaneId> = panes
            .iter()
            .copied()
            .filter(|pane| by_pane.contains_key(pane))
            .collect();
        let tree = match bound.as_slice() {
            [] => continue,
            [only] => Some(LayoutTree::Leaf(*only)),
            _ => tree_for(tab_idx),
        };
        match tree {
            Some(tree) => {
                if let Some(layout) =
                    tree.filter_map(&mut |pane| place(&mut by_pane, &mut agents, pane))
                {
                    agents.tabs.push(layout);
                }
            }
            // No tree to be had: still record every agent, a tab each.
            None => {
                for pane in bound {
                    if let Some(index) = place(&mut by_pane, &mut agents, pane) {
                        agents.tabs.push(LayoutTree::Leaf(index));
                    }
                }
            }
        }
    }

    // Bound to a pane no tab listed: keep it rather than lose the session.
    let mut leftover: Vec<PaneId> = by_pane.keys().copied().collect();
    leftover.sort_unstable();
    for pane in leftover {
        if let Some(index) = place(&mut by_pane, &mut agents, pane) {
            agents.tabs.push(LayoutTree::Leaf(index));
        }
    }
    agents
}

/// The title a resumed session's tab starts with: the session's own title when
/// it has one, so three restored tabs are not all called "Claude resume".
///
/// It is the pane's spawn title, which only shows while the agent has not set a
/// title of its own -- and Claude inside WSL never does.
fn resume_tab_title(session_title: Option<&str>, session_id: &str, adapter_label: &str) -> String {
    const MAX_CHARS: usize = 60;
    match session_title.map(str::trim) {
        // A herd row with nothing better is named by its id, which is not a title.
        Some(title) if !title.is_empty() && title != session_id => {
            if title.chars().count() > MAX_CHARS {
                let cut: String = title.chars().take(MAX_CHARS - 1).collect();
                format!("{}…", cut.trim_end())
            } else {
                title.to_string()
            }
        }
        _ => format!("{adapter_label} resume"),
    }
}

/// The distro a resolved spawn domain runs in, or `None` when the domain is
/// not a WSL domain (or cannot be named).
fn spawn_domain_distro(domain: &SpawnTabDomain, config: &config::ConfigHandle) -> Option<String> {
    match domain {
        SpawnTabDomain::DomainName(name) => wsl_paths::distro_for_domain(name, config),
        _ => None,
    }
}

/// Move the start directory of a [`wsl_paths::wsl_exec_argv`] spawn into its
/// argv as `wsl.exe --cd`, returning the cwd the spawn itself should keep.
///
/// That spawn runs on the local domain, whose own cwd cannot carry a Linux
/// directory: it is not a directory from this process, so the Windows spawn
/// quietly falls back to the profile directory. The directory goes to `--cd`
/// in its Windows form (`C:\…`, or the `\\wsl.localhost\` share), the same
/// form the WSL-domain resume hands `wsl.exe --cd` — a bare Linux path there
/// was seen to hang it — or as `~` when it has no Windows form. Any other argv
/// is returned unchanged with its cwd.
fn wsl_exec_start_dir(argv: &mut Vec<String>, cwd: Option<PathBuf>) -> Option<PathBuf> {
    let Some(distro) = wsl_paths::wsl_exec_distro(argv).map(str::to_string) else {
        return cwd;
    };
    let dir = cwd
        .as_ref()
        .map(|cwd| cwd.to_string_lossy().into_owned())
        .and_then(|cwd| {
            if cwd.starts_with('/') {
                wsl_paths::wsl_to_windows(&cwd, &distro)
                    .map(|path| path.to_string_lossy().into_owned())
            } else {
                Some(cwd)
            }
        })
        .unwrap_or_else(|| wsl_paths::WSL_HOME_CWD.to_string());
    wsl_paths::set_wsl_exec_cwd(argv, &dir);
    None
}

/// The restore row's text, e.g. `"Reopen last session (7 agents, 2 windows)"`.
///
/// Pure so the pluralisation is testable without a window.
fn restore_row_label(set: &tgz_last_session::LastWindowSet, with_shells: bool) -> String {
    let agents = set.agent_count();
    let shells = if with_shells { set.shell_count() } else { 0 };
    let plural = |n: usize| if n == 1 { "" } else { "s" };
    let mut parts = vec![format!("{agents} agent{}", plural(agents))];
    if shells > 0 {
        parts.push(format!("{shells} shell{}", plural(shells)));
    }
    if set.window_count > 1 {
        parts.push(format!("{} windows", set.window_count));
    }
    format!("Reopen last session ({})", parts.join(", "))
}

/// What a restore click will actually do.
#[derive(Debug, Default, PartialEq, Eq)]
struct RestorePlan {
    /// Sessions to spawn, in capture order.
    spawn: Vec<SnapshotSession>,
    /// Why the other entries were dropped, for the summary toast.
    skips: agent_launch::RestoreSkips,
}

/// Decide which snapshot entries are worth spawning.
///
/// Pure — no config handle, no mux, no filesystem — so the cap, the dedup and the
/// id gate are testable. Per-entry rejections are *counted*, never fatal: one
/// uninstalled vendor must not cost the user the other five sessions.
fn plan_session_restore(
    entries: &[SnapshotSession],
    live: &HashSet<(String, String)>,
    enabled_adapters: &HashSet<String>,
    cap: usize,
) -> RestorePlan {
    let mut plan = RestorePlan::default();
    let mut planned = HashSet::new();
    for entry in entries {
        let key = (entry.adapter_id.clone(), entry.session_id.clone());
        let skips = &mut plan.skips;
        if !crate::agent_herd::sessions::session_id_is_sane(&entry.session_id) {
            skips.invalid += 1;
        } else if !enabled_adapters.contains(&entry.adapter_id) {
            skips.adapter_off += 1;
        } else if live.contains(&key) {
            // Already running — here, in another window, or in another process.
            // Restoring it again would point two agents at one transcript.
            skips.running += 1;
        } else if !planned.insert(key) {
            skips.invalid += 1;
        } else if plan.spawn.len() >= cap {
            skips.over_limit += 1;
        } else {
            plan.spawn.push(entry.clone());
        }
    }
    plan
}

/// The tabs a restore spawns: each offered tab with every session swapped for
/// its spawn command, and sessions that got none pruned out.
///
/// A spawn is taken at most once, so a session the offer somehow lists twice
/// still opens one pane.
fn restore_tab_plans<T>(
    tabs: &[RestoreTab],
    mut spawns: HashMap<(String, String), T>,
) -> Vec<LayoutTree<T>> {
    tabs.iter()
        .cloned()
        .filter_map(|tab| {
            tab.filter_map(&mut |session: SnapshotSession| {
                spawns.remove(&(session.adapter_id, session.session_id))
            })
        })
        .collect()
}

/// Buttons offered by an expanded herd row, in display order.
///
/// A detached agent has no pane to focus, attach to, read logs from or signal,
/// so it is offered the one thing that can work: relaunching it through its
/// adapter's resume command.
fn agent_row_actions(agent: &HerdAgent, show_stop: bool) -> Vec<AgentRowAction> {
    if agent.is_detached() {
        return vec![AgentRowAction::Resume];
    }
    let mut actions = vec![AgentRowAction::Focus];
    if agent.can_attach {
        actions.push(AgentRowAction::Attach);
    }
    if agent.can_open_logs {
        actions.push(AgentRowAction::Logs);
    }
    if show_stop && agent.can_stop() {
        actions.push(AgentRowAction::Stop);
    }
    // The log overlay is only meaningful when we actually read a transcript.
    if agent.activity.is_some() {
        actions.push(AgentRowAction::Log);
    }
    if agent
        .session_id
        .as_deref()
        .map(|s| !s.is_empty())
        .unwrap_or(false)
    {
        actions.push(AgentRowAction::CopyId);
    }
    if agent.cwd.is_some() {
        actions.push(AgentRowAction::Transcript);
    }
    actions
}

/// Which disk-scanned sessions the herd should list.
///
/// Drops sessions whose vendor the user disabled, hides harness-spawned
/// processes unless asked for, and collapses repeats. Identity is
/// `(vendor, session_id, pid)`: SDK siblings share one session id across
/// several files, so the id alone both over- and under-counts.
fn herd_sessions_for_display(
    sessions: &[VendorSession],
    adapters: &config::AgentAdaptersConfig,
    show_non_interactive: bool,
) -> Vec<VendorSession> {
    let mut seen: HashSet<(String, String, u32)> = HashSet::new();
    sessions
        .iter()
        .filter(|session| vendor_session_adapter_enabled(adapters, &session.vendor))
        .filter(|session| session.interactive || show_non_interactive)
        .filter(|session| {
            seen.insert((
                session.vendor.adapter_id().to_string(),
                session.session_id.clone(),
                session.pid,
            ))
        })
        .cloned()
        .collect()
}

/// Which toolbelt a pane gets.
///
/// Resolved once per paint, in one place, and carried into every downstream
/// decision — buttons, geometry, copy-menu rows — so nothing has to ask "is
/// this an agent?" a second time. `detect_agent_pane` is the expensive half
/// (user vars, viewport fingerprint, cache probe), so its result travels here
/// rather than being recomputed.
pub(crate) enum PaneToolbeltKind {
    /// A detected agent pane: the full strip, always visible.
    Agent(AgentPaneState),
    /// A plain shell or ssh pane: one Copy button.
    Shell,
}

/// What a pane copy put on the clipboard, and what to say about it.
pub(crate) struct PaneCopyResult {
    pub text: String,
    pub message: String,
    /// Toast title, per pane kind.
    pub title: &'static str,
    /// How many secrets the copy redacted. A copy started from a button
    /// confirms itself with the checkmark and only toasts when this is
    /// non-zero (or nothing was copied), so the count is not lost.
    pub redacted: usize,
}

/// What a left click on a Copy icon copies (tab row or agent toolbelt); a
/// right click opens the menu instead. `pane_toolbelt.shell_copy_click` and
/// `pane_toolbelt.agent_copy_click` choose; out of the box both copy the
/// whole pane or conversation without secrets.
///
/// An agent identified only by its title or by text on screen never gets an
/// unredacted copy from a click, whatever was chosen: visible text and titles
/// are something any program can print, and must not be able to turn a click
/// that would have redacted into one that does not.
pub(crate) fn sidebar_copy_click_action(
    kind: &PaneToolbeltKind,
    shell: config::ShellCopyClick,
    agent: config::AgentCopyClick,
) -> PaneCopyAction {
    use config::{AgentCopyClick as A, ShellCopyClick as S};
    match kind {
        PaneToolbeltKind::Shell => match shell {
            S::PaneNoSecrets => PaneCopyAction::ShellRedacted(ShellCopyAction::WholePane),
            S::LastOutputNoSecrets => {
                PaneCopyAction::ShellRedacted(ShellCopyAction::LastCommandOutput)
            }
            S::Pane => PaneCopyAction::Shell(ShellCopyAction::WholePane),
            S::LastOutput => PaneCopyAction::Shell(ShellCopyAction::LastCommandOutput),
            S::LastCommandAndOutput => {
                PaneCopyAction::Shell(ShellCopyAction::LastCommandWithOutput)
            }
        },
        PaneToolbeltKind::Agent(state) => {
            let (action, redacted) = match agent {
                A::ConversationNoSecrets => (AgentCopyAction::Conversation, true),
                A::LastMessageNoSecrets => (AgentCopyAction::LastAgentMessage, true),
                A::Conversation => (AgentCopyAction::Conversation, false),
                A::LastMessage => (AgentCopyAction::LastAgentMessage, false),
                A::Markdown => (AgentCopyAction::Markdown, false),
                A::Summary => (AgentCopyAction::Summary, false),
            };
            let trusted = matches!(
                state.evidence,
                AgentEvidence::UserVar | AgentEvidence::Process
            );
            if redacted || !trusted {
                PaneCopyAction::AgentRedacted(action)
            } else {
                PaneCopyAction::Agent(action)
            }
        }
    }
}

/// The copy menu for this kind of pane, including the "(no secrets)" rows.
///
/// Those rows copy the whole pane and its last message (agent) or last output
/// (shell) with recognised secrets redacted. They are left out when
/// `secret_masking` already redacts every copy action, where they would only
/// repeat the rows above them.
pub(crate) fn pane_copy_menu_items_with_redacted(
    kind: &PaneToolbeltKind,
    copies_already_redact: bool,
) -> Vec<(&'static str, PaneCopyAction)> {
    let mut items = pane_copy_menu_items(kind);
    if copies_already_redact {
        return items;
    }
    match kind {
        PaneToolbeltKind::Agent(_) => {
            items.push((
                "Copy conversation (no secrets)",
                PaneCopyAction::AgentRedacted(AgentCopyAction::Conversation),
            ));
            items.push((
                "Copy last message (no secrets)",
                PaneCopyAction::AgentRedacted(AgentCopyAction::LastAgentMessage),
            ));
        }
        PaneToolbeltKind::Shell => {
            items.push((
                "Copy pane (no secrets)",
                PaneCopyAction::ShellRedacted(ShellCopyAction::WholePane),
            ));
            items.push((
                "Copy last output (no secrets)",
                PaneCopyAction::ShellRedacted(ShellCopyAction::LastCommandOutput),
            ));
        }
    }
    items
}

/// Rows the copy menu offers on this kind of pane.
///
/// Pure and per-kind so the two lists can be tested without a window. Wording
/// mirrors the toolbelt buttons: short, verb-first, no vendor names.
pub(crate) fn pane_copy_menu_items(kind: &PaneToolbeltKind) -> Vec<(&'static str, PaneCopyAction)> {
    match kind {
        PaneToolbeltKind::Agent(_) => vec![
            (
                "Copy conversation",
                PaneCopyAction::Agent(AgentCopyAction::Conversation),
            ),
            (
                "Copy as Markdown",
                PaneCopyAction::Agent(AgentCopyAction::Markdown),
            ),
            (
                "Copy last message",
                PaneCopyAction::Agent(AgentCopyAction::LastAgentMessage),
            ),
            (
                "Copy agent details",
                PaneCopyAction::Agent(AgentCopyAction::Summary),
            ),
        ],
        PaneToolbeltKind::Shell => vec![
            (
                "Copy last output",
                PaneCopyAction::Shell(ShellCopyAction::LastCommandOutput),
            ),
            (
                "Copy last command and output",
                PaneCopyAction::Shell(ShellCopyAction::LastCommandWithOutput),
            ),
            (
                "Copy pane",
                PaneCopyAction::Shell(ShellCopyAction::WholePane),
            ),
        ],
    }
}

/// The agent row menu's actions in display order, each with whether a
/// divider goes above it: everything as given, except that Stop moves to the
/// end and is set apart, where a slip of the pointer is least likely to land.
pub(crate) fn agent_row_menu_order(actions: &[AgentRowAction]) -> Vec<(AgentRowAction, bool)> {
    let mut ordered: Vec<(AgentRowAction, bool)> = actions
        .iter()
        .filter(|action| **action != AgentRowAction::Stop)
        .map(|action| (*action, false))
        .collect();
    if actions.contains(&AgentRowAction::Stop) {
        let divider = !ordered.is_empty();
        ordered.push((AgentRowAction::Stop, divider));
    }
    ordered
}

/// Width of the copy menu in physical pixels.
///
/// `PANE_COPY_MENU_W` is the floor, scaled for DPI like the rest of the menu's
/// geometry. The text cell is DPI-sized too, so an unscaled floor fit only ~17
/// columns at 2x and clipped two shell rows to the same "Copy last command".
/// Widened to the longest label, then capped at what the window allows.
pub(crate) fn pane_copy_menu_width<'a>(
    labels: impl IntoIterator<Item = &'a str>,
    cell_width: f32,
    text_inset: f32,
    dpi_scale: f32,
    window_w: f32,
) -> f32 {
    let label_cols = labels
        .into_iter()
        .map(|label| unicode_column_width(label, None))
        .max()
        .unwrap_or(0);
    // One spare cell absorbs the floor in `sidebar_text_cols`.
    let label_w = (label_cols + 1) as f32 * cell_width + 2. * text_inset;
    let max_w = (window_w - 2. * FLOAT_GAP).max(0.);
    (PANE_COPY_MENU_W * dpi_scale).max(label_w).min(max_w)
}

/// Where the user dragged the agent toolbelt to: the distance of the strip's
/// top-right corner from the pane's top-right corner, in DPI-independent
/// pixels. One position for every agent pane, so it is relative to the corner
/// the strip lives in by default rather than to any one pane's size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaneToolbeltOffset {
    pub right: f32,
    pub top: f32,
}

/// The rects one toolbelt paint used, in window pixels. Kept from the last
/// paint so a drag can start from where the strip actually was.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaneToolbeltGeometry {
    /// The whole pane, not the part a floating Changes panel leaves clear: a
    /// dragged strip may go anywhere on its pane.
    pub pane: RectF,
    pub strip: RectF,
    pub dpi_scale: f32,
}

/// `value` clamped into `lo..=hi`, or `lo` when the span is empty (a strip
/// wider than its pane keeps its left edge on the pane).
fn clamp_span(value: f32, lo: f32, hi: f32) -> f32 {
    if hi < lo {
        lo
    } else {
        value.clamp(lo, hi)
    }
}

/// Top-left corner of the toolbelt strip.
///
/// With no `offset` this is the configured spot: `clear_w` from the pane's
/// left edge (the part a floating Changes panel leaves uncovered), inset from
/// the right, at the top or bottom. A dragged strip keeps its distance from
/// the pane's top-right corner, clamped so all of it stays on the pane.
fn pane_toolbelt_origin(
    pane: RectF,
    clear_w: f32,
    tool_size: (f32, f32),
    position: PaneToolbeltPosition,
    offset: Option<PaneToolbeltOffset>,
    dpi_scale: f32,
) -> (f32, f32) {
    let (tool_w, strip_h) = tool_size;
    let Some(offset) = offset else {
        let x = pane.min_x() + clear_w - tool_w - PANE_TOOLBELT_RIGHT_INSET;
        let y = match position {
            PaneToolbeltPosition::Top => pane.min_y() + FLOAT_GAP,
            PaneToolbeltPosition::Bottom => pane.max_y() - strip_h - FLOAT_GAP,
        };
        return (x, y);
    };
    let x = pane.max_x() - offset.right * dpi_scale - tool_w;
    let y = pane.min_y() + offset.top * dpi_scale;
    (
        clamp_span(
            x,
            pane.min_x() + FLOAT_GAP,
            pane.max_x() - tool_w - FLOAT_GAP,
        ),
        clamp_span(
            y,
            pane.min_y() + FLOAT_GAP,
            pane.max_y() - strip_h - FLOAT_GAP,
        ),
    )
}

/// The offset that puts the strip `delta` pixels away from where `start` had
/// it, clamped to the pane exactly as [`pane_toolbelt_origin`] would, so a
/// strip dragged past an edge comes back the moment the pointer does.
pub(crate) fn pane_toolbelt_dragged_offset(
    start: &PaneToolbeltGeometry,
    delta: (f32, f32),
) -> PaneToolbeltOffset {
    let pane = start.pane;
    let strip = start.strip;
    let x = clamp_span(
        strip.min_x() + delta.0,
        pane.min_x() + FLOAT_GAP,
        pane.max_x() - strip.width() - FLOAT_GAP,
    );
    let y = clamp_span(
        strip.min_y() + delta.1,
        pane.min_y() + FLOAT_GAP,
        pane.max_y() - strip.height() - FLOAT_GAP,
    );
    let scale = start.dpi_scale.max(f32::EPSILON);
    PaneToolbeltOffset {
        right: (pane.max_x() - (x + strip.width())) / scale,
        top: (y - pane.min_y()) / scale,
    }
}

/// Per-kind strip content and width floor, resolved before any drawing.
///
/// Exists so a one-button shell strip is not padded out to the agent strip's
/// 360px floor with a status dot that means nothing on a shell.
pub(crate) struct PaneToolbeltLayout {
    /// Status-dot diameter. Zero on a plain pane: the dot means *agent status*,
    /// and a dot that means nothing is exactly the drift this split removes.
    dot_size: f32,
    /// Label variants, widest first. Empty on a plain pane.
    label_fallbacks: Vec<String>,
    /// Width floor. The agent strip keeps its floor so the vendor label has
    /// room to be readable; a strip with no label is exactly its buttons wide.
    min_w: f32,
}

fn pane_toolbelt_layout(kind: &PaneToolbeltKind, dpi_scale: f32) -> PaneToolbeltLayout {
    let agent = match kind {
        PaneToolbeltKind::Shell => {
            return PaneToolbeltLayout {
                dot_size: 0.,
                label_fallbacks: Vec::new(),
                min_w: 0.,
            };
        }
        PaneToolbeltKind::Agent(agent) => agent,
    };

    let status = if agent.status == AgentStatus::Unknown {
        String::new()
    } else {
        format!(" {}", agent.status.label())
    };
    let kind_label = agent.kind.label();
    // Ordered widest -> narrowest. The render region hard-truncates to whole
    // cells with no ellipsis, so instead of letting "Claude agent opus" clip
    // to "Claude agent o", we pick the widest whole variant that fits.
    let mut label_fallbacks: Vec<String> = Vec::new();
    match &agent.model {
        Some(model) => {
            label_fallbacks.push(format!("{} agent {}{}", kind_label, model, status));
            label_fallbacks.push(format!("{} agent {}", kind_label, model));
            if !status.is_empty() {
                label_fallbacks.push(format!("{} agent{}", kind_label, status));
            }
            label_fallbacks.push(format!("{} agent", kind_label));
        }
        None => {
            label_fallbacks.push(format!("{} agent{}", kind_label, status));
            label_fallbacks.push(format!("{} agent", kind_label));
        }
    }
    label_fallbacks.push(kind_label.to_string());

    PaneToolbeltLayout {
        dot_size: PANE_TOOLBELT_DOT_SIZE * dpi_scale,
        label_fallbacks,
        min_w: PANE_TOOLBELT_MIN_W,
    }
}

fn pane_toolbelt_buttons(
    agent_ui: &config::AgentUiConfig,
    kind: &PaneToolbeltKind,
    adapter: Option<&AgentAdapterConfig>,
    rich_input_enabled: bool,
    rich_input_docked: bool,
) -> Vec<(&'static str, PaneToolbeltAction)> {
    // Nothing below this point consults `agent_ui`: the plain strip is not an
    // agent surface and must survive `agent_ui.enabled = false`. Copy is also
    // the one action that never needs a trust gate, so there is nothing to
    // check beyond the pane kind itself.
    let agent = match kind {
        PaneToolbeltKind::Shell => {
            return vec![("Copy", PaneToolbeltAction::CopyMenu)];
        }
        PaneToolbeltKind::Agent(agent) => agent,
    };

    if !agent_ui.enabled
        || !agent_ui.show_pane_toolbelt
        || adapter.map(|adapter| !adapter.enabled).unwrap_or(false)
    {
        return Vec::new();
    }

    let mut buttons = Vec::new();
    if agent.actions.interrupt
        && matches!(agent.status, AgentStatus::Running | AgentStatus::Streaming)
    {
        buttons.push(("Stop", PaneToolbeltAction::Interrupt));
    }
    // No Copy here: every tab's sidebar row carries the Copy icon, agent tabs
    // included, and it opens this pane's agent copy menu. A second Copy on the
    // floating strip meant two controls for one thing, in two places.
    if agent.actions.attach {
        buttons.push(("Attach", PaneToolbeltAction::Attach));
    }
    if agent.actions.resume {
        buttons.push(("Resume", PaneToolbeltAction::Resume));
    }
    if agent.actions.open_logs {
        buttons.push((
            agent_detail_button_label(agent.adapter_id.as_deref(), adapter),
            PaneToolbeltAction::OpenLogs,
        ));
    }
    if rich_input_enabled {
        if rich_input_docked {
            // Button that activates the persistent docked input strip for this
            // agent pane (the strip is not shown until toggled here).
            buttons.push(("Input", PaneToolbeltAction::DockInput));
        } else {
            buttons.push(("Compose", PaneToolbeltAction::Compose));
        }
    }
    buttons
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AgentDetectionCacheKey {
    foreground_process: Option<String>,
    pane_title: String,
    relevant_user_vars: Vec<(String, String)>,
    viewport_top: isize,
    viewport_rows: usize,
    visible_fingerprint: u64,
    /// Hash of the pane's OSC 7501 program status records; 0 when it holds
    /// none. A program changing its report is a status change the screen
    /// may never show.
    program_status: u64,
    /// Whether the herd sees a subagent working inside this pane's agent. In
    /// the key so a subagent starting or going quiet is never answered from
    /// an entry derived before it did, however still the parent's screen is.
    subagent_working: bool,
}

/// One sample of a pane's output activity, carried from the top of
/// `detect_agent_pane` to whichever cache entry that call ends up writing.
#[derive(Clone, Copy, Debug)]
struct PaneOutputActivity {
    seqno: SequenceNo,
    changed_at: Option<Instant>,
    active_since: Option<Instant>,
    /// Whether this counts as work in progress right now.
    busy: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct AgentDetectionCacheEntry {
    key: AgentDetectionCacheKey,
    state: Option<AgentPaneState>,
    last_wait_notification: Option<Instant>,
    detected_at: Instant,
    /// When the current status was last observed fresh, for the running grace.
    status_at: Instant,
    /// Whether `status` is a grace hold rather than what the screen actually
    /// says. The identity fast path keys on a fingerprint of the visible text,
    /// and a finished agent stops redrawing -- so a held status would be
    /// returned unchanged forever and the grace could never expire. While this
    /// is set, the fast path is skipped so the hold gets re-evaluated.
    status_held: bool,
    /// Consecutive detections agreeing on an adapter that is not the
    /// established one, for the identity switch hysteresis.
    pending_switch: Option<(String, u32)>,
    /// When this pane entered the waiting queue (a `WaitingForInput`
    /// transition). `None` otherwise. Drives the waiting-queue UX.
    waiting_since: Option<Instant>,
    /// When the user acknowledged this pane's *current* waiting episode, by
    /// keeping it focused for `agent_ui.waiting_ack_ms` or by clicking its row.
    ///
    /// The active pane of a focused window is also excluded from the queue at
    /// query time, but that exclusion alone is not enough: it stops applying
    /// the moment focus moves elsewhere, so the glow came back on a pane the
    /// user had already dealt with. Recording the acknowledgement makes it
    /// stick. Cleared when a *new* waiting episode begins, so a later prompt
    /// re-arms the glow — see the reset beside `next_waiting_since`.
    acknowledged_at: Option<Instant>,
    /// Since when the pane has been focused without a break during its current,
    /// still unacknowledged waiting episode. Becomes `acknowledged_at` once it
    /// is `agent_ui.waiting_ack_ms` old; see [`next_waiting_ack`].
    focused_since: Option<Instant>,
    /// The agent identity was lost (became non-agent) while the window was
    /// unfocused, so the user probably never saw it finish. Experimental; only
    /// consulted when `agent_ui.track_exited_unseen` is on.
    unseen_exited_since: Option<Instant>,
    /// When this pane first presented as an agent, for the slide-in. Reset if
    /// the pane stops being an agent, so a second agent started in the same
    /// pane slides in again.
    first_seen_at: Option<Instant>,
    /// When the agent last stopped working, for the one-shot resolve ring.
    /// Cleared when it starts working again.
    done_ring_started_at: Option<Instant>,
    /// The pane's sequence number as of the last sample, for the output-activity
    /// signal. Sampled before the detection fast path, so a burst is still seen
    /// while cached state is being served.
    last_seqno: SequenceNo,
    /// When `last_seqno` last changed.
    seqno_changed_at: Option<Instant>,
    /// When the current burst of output started -- the first change after a
    /// quiet period longer than [`AGENT_OUTPUT_ACTIVITY_WINDOW`].
    seqno_active_since: Option<Instant>,
    /// Hash of the spinner-led line as of the last screen read, and when it
    /// last differed from the read before it. A live spinner mutates; the
    /// summary an agent leaves behind is frozen, and comparing the line across
    /// frames is the only test for that which no vendor's wording can defeat.
    spinner_line: Option<u64>,
    spinner_changed_at: Option<Instant>,
}

/// Agent identity carried over from this pane's previous detection.
#[derive(Clone, Debug, PartialEq)]
struct StickyAgentIdentity {
    adapter_id: Option<String>,
    kind: AgentKind,
    evidence: AgentEvidence,
    trusted_controls: bool,
}

/// Identity to reuse when the current frame found no fresh evidence.
///
/// Title and visible-text evidence are both transient: agents rewrite the pane
/// title as their task changes, and the identifying startup banner scrolls out
/// of the visible region. Neither means the agent went away, so the badge must
/// not flicker off. What it *must not* do is outlive its evidence indefinitely,
/// which is how one bad frame pinned a wrong badge for the whole life of a
/// `node` process. So reuse is scoped to the class that earned it:
///
/// - process / user-var identities last as long as that anchor is unchanged;
/// - title-derived identities die with the title they came from, whatever the
///   process is;
/// - visible-text and metadata identities expire after a TTL and must be
///   re-earned.
fn sticky_agent_identity(
    previous: Option<&AgentDetectionCacheEntry>,
    key: &AgentDetectionCacheKey,
    now: Instant,
    trust_visible: bool,
) -> Option<StickyAgentIdentity> {
    let entry = previous?;
    let state = entry.state.as_ref()?;
    let previous_key = &entry.key;
    if previous_key.relevant_user_vars != key.relevant_user_vars
        || previous_key.foreground_process != key.foreground_process
    {
        return None;
    }
    if !state.evidence.survives_title_change() && previous_key.pane_title != key.pane_title {
        return None;
    }
    match state.evidence {
        AgentEvidence::VisibleChrome | AgentEvidence::Metadata => {
            if now.duration_since(entry.detected_at) >= AGENT_STICKY_VISIBLE_TTL {
                return None;
            }
        }
        _ => {}
    }
    Some(StickyAgentIdentity {
        adapter_id: state.adapter_id.clone(),
        kind: state.kind.clone(),
        evidence: state.evidence,
        // Trust never outlives the class that granted it: a bit computed while
        // `trust_visible_evidence` was on must not survive turning it off.
        trusted_controls: state.trusted_controls && state.evidence.is_trusted(trust_visible),
    })
}

trait AgentAdapter {
    fn supported_actions(&self, vars: &HashMap<String, String>) -> AgentActions;
}

struct PassiveAgentAdapter;

impl AgentAdapter for PassiveAgentAdapter {
    fn supported_actions(&self, _vars: &HashMap<String, String>) -> AgentActions {
        AgentActions {
            interrupt: true,
            copy_summary: true,
            attach: false,
            resume: false,
            open_logs: false,
        }
    }
}

fn parse_u64_var(vars: &HashMap<String, String>, key: &str) -> Option<u64> {
    user_var(vars, key).and_then(|value| value.replace(',', "").parse::<u64>().ok())
}

fn has_agent_metadata_evidence(vars: &HashMap<String, String>) -> bool {
    [
        "agent.model",
        "agent.status",
        "agent.session_id",
        "agent.session",
        "agent.input_tokens",
        "agent.output_tokens",
        "agent.total_tokens",
        "agent.cost",
        "agent.estimated_cost",
    ]
    .iter()
    .any(|key| user_var(vars, key).is_some())
}

fn adapter_kind_from_id(id: &str, adapter: &AgentAdapterConfig) -> AgentKind {
    AgentKind::from_adapter_id(id).unwrap_or_else(|| AgentKind::Unknown(adapter_label(adapter, id)))
}

/// Strength of the evidence that identified an agent, strongest first.
///
/// `Ord` *is* the precedence policy. Nothing else may reorder candidates — in
/// particular adapter map order must never decide identity, which is how an
/// alphabetically-first adapter ("amp") won ties against a correct process-name
/// match.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum AgentEvidence {
    /// `agent.kind` / `agent.adapter` user vars.
    UserVar,
    /// Foreground process basename matched `process_names`.
    Process,
    /// A multi-word `title_patterns` entry matched the pane title.
    TitlePhrase,
    /// The adapter's own TUI chrome is on screen, with enough exclusive signals
    /// agreeing. Cannot be produced by merely echoing a brand name.
    VisibleChrome,
    /// A single bare brand token matched the title. A pane title is prose the
    /// user or the agent typed ("fix the amp meter bug"), so it ranks below the
    /// running agent's own chrome.
    TitleToken,
    /// Generic `agent.*` telemetry with no identity of its own.
    Metadata,
}

impl AgentEvidence {
    /// Evidence classes allowed to unlock Resume/Attach/Details.
    fn is_trusted(self, trust_visible: bool) -> bool {
        match self {
            Self::UserVar | Self::Process | Self::TitlePhrase | Self::TitleToken => true,
            Self::VisibleChrome => trust_visible,
            Self::Metadata => false,
        }
    }

    /// Whether an identity from this class survives a pane retitling itself.
    ///
    /// Title-derived identities must not: they were only ever as good as the
    /// title they came from, and Claude rewrites its title every turn.
    fn survives_title_change(self) -> bool {
        !matches!(self, Self::TitlePhrase | Self::TitleToken)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AgentIdentityCandidate {
    adapter_id: Option<String>,
    kind: AgentKind,
    evidence: AgentEvidence,
    /// Distinct adapter-exclusive patterns that agreed. Breaks ties *within* one
    /// evidence class only.
    signals: u32,
}

/// Strongest class wins; within a class, most agreeing signals wins.
///
/// A genuine tie between two *different* adapters is never broken by ordering:
/// for the weak classes that shape is precisely the false positive, so it
/// yields `None`; for strong classes something is certainly there and it yields
/// an unnamed agent instead of guessing which one.
fn resolve_agent_identity(
    mut candidates: Vec<AgentIdentityCandidate>,
) -> Option<AgentIdentityCandidate> {
    candidates.sort_by(|a, b| a.evidence.cmp(&b.evidence).then(b.signals.cmp(&a.signals)));
    let best = candidates.first()?.clone();
    let tied_other_adapter = candidates
        .iter()
        .skip(1)
        .filter(|candidate| {
            candidate.evidence == best.evidence && candidate.signals == best.signals
        })
        .any(|candidate| candidate.adapter_id != best.adapter_id);
    if !tied_other_adapter {
        return Some(best);
    }
    match best.evidence {
        AgentEvidence::UserVar | AgentEvidence::Process | AgentEvidence::TitlePhrase => {
            Some(AgentIdentityCandidate {
                adapter_id: None,
                kind: AgentKind::Unknown("Agent".to_string()),
                ..best
            })
        }
        _ => None,
    }
}

/// Every adapter whose `title_patterns` match, in deterministic order.
///
/// A multi-word pattern is a phrase and outranks visible text; a bare token is
/// weak evidence. Matching is word-boundary in both cases — the plain substring
/// matcher this path used before made "amp" fire on "example" and "&amp;".
fn title_agent_candidates(
    title: &str,
    adapters: impl Iterator<Item = (String, AgentAdapterConfig)>,
) -> Vec<AgentIdentityCandidate> {
    let lower = title.to_ascii_lowercase();
    let mut candidates = Vec::new();
    for (id, adapter) in adapters {
        if !adapter.enabled {
            continue;
        }
        let mut phrase_hits = 0;
        let mut token_hits = 0;
        for pattern in &adapter.title_patterns {
            let pattern = pattern.trim();
            if pattern.is_empty() || !agent_word_pattern_matches_pre_lowered(&lower, pattern) {
                continue;
            }
            if pattern.starts_with("re:") || pattern.contains(char::is_whitespace) {
                phrase_hits += 1;
            } else {
                token_hits += 1;
            }
        }
        let (evidence, signals) = if phrase_hits > 0 {
            (AgentEvidence::TitlePhrase, phrase_hits)
        } else if token_hits > 0 {
            (AgentEvidence::TitleToken, token_hits)
        } else {
            continue;
        };
        candidates.push(AgentIdentityCandidate {
            kind: adapter_kind_from_id(&id, &adapter),
            adapter_id: Some(id),
            evidence,
            signals,
        });
    }
    candidates
}

/// Lowercased patterns claimed by more than one enabled adapter.
///
/// They still drive status but carry zero identity weight: "esc to interrupt" is
/// printed by Claude, Codex and Copilot alike and cannot say which one it is.
fn ambiguous_agent_patterns(adapters: &[(String, AgentAdapterConfig)]) -> HashSet<String> {
    let mut seen: HashMap<String, usize> = HashMap::new();
    for (_, adapter) in adapters {
        if !adapter.enabled {
            continue;
        }
        let mut adapter_patterns: HashSet<String> = HashSet::new();
        for pattern in adapter
            .visible_patterns
            .iter()
            .chain(&adapter.running_patterns)
            .chain(&adapter.chrome_patterns)
        {
            let pattern = pattern.trim().to_ascii_lowercase();
            if !pattern.is_empty() {
                adapter_patterns.insert(pattern);
            }
        }
        for pattern in adapter_patterns {
            *seen.entry(pattern).or_insert(0) += 1;
        }
    }
    seen.into_iter()
        .filter(|(_, count)| *count > 1)
        .map(|(pattern, _)| pattern)
        .collect()
}

/// Distinct adapter-exclusive visible patterns matching `text_lower`, as
/// `(identity_total, chrome_or_running_hits)`.
fn visible_identity_signals(
    text_lower: &str,
    adapter: &AgentAdapterConfig,
    ambiguous: &HashSet<String>,
) -> (u32, u32) {
    let mut identity = 0;
    let mut chrome = 0;
    let mut matched: HashSet<String> = HashSet::new();
    let chrome_and_running: HashSet<&String> = adapter
        .running_patterns
        .iter()
        .chain(&adapter.chrome_patterns)
        .collect();
    for pattern in adapter
        .visible_patterns
        .iter()
        .chain(&adapter.running_patterns)
        .chain(&adapter.chrome_patterns)
    {
        let trimmed = pattern.trim();
        let lowered = trimmed.to_ascii_lowercase();
        if trimmed.is_empty() || ambiguous.contains(&lowered) || !matched.insert(lowered) {
            continue;
        }
        if !agent_word_pattern_matches_pre_lowered(text_lower, trimmed) {
            continue;
        }
        identity += 1;
        if chrome_and_running.contains(pattern) {
            chrome += 1;
        }
    }
    (identity, chrome)
}

/// Adapters whose visible evidence clears the bar, as `VisibleChrome` candidates.
///
/// The bar is: at least one chrome/running hit — waived for adapters that
/// declare none, so user-configured adapters behave as before — plus enough
/// exclusive hits overall. The chrome requirement is load-bearing: this project's
/// own config source contains the literals "claude code" and "claude team" on
/// adjacent lines, so brand phrases alone would badge any pane merely reading it.
fn visible_agent_candidates(
    text: &str,
    adapters: &[(String, AgentAdapterConfig)],
    ambiguous: &HashSet<String>,
    min_signals: u32,
) -> Vec<AgentIdentityCandidate> {
    let lower = text.to_ascii_lowercase();
    let mut candidates = Vec::new();
    for (id, adapter) in adapters {
        if !adapter.enabled {
            continue;
        }
        let declares_chrome =
            !adapter.chrome_patterns.is_empty() || !adapter.running_patterns.is_empty();
        let (identity, chrome) = visible_identity_signals(&lower, adapter, ambiguous);
        if identity == 0 || (declares_chrome && chrome == 0) {
            continue;
        }
        let exclusive_total = adapter
            .visible_patterns
            .iter()
            .chain(&adapter.running_patterns)
            .chain(&adapter.chrome_patterns)
            .filter(|pattern| !ambiguous.contains(&pattern.trim().to_ascii_lowercase()))
            .count() as u32;
        // Clamped by what the adapter actually declares, so a custom adapter
        // with one distinctive string still matches at the default threshold.
        if identity < min_signals.min(exclusive_total.max(1)) {
            continue;
        }
        candidates.push(AgentIdentityCandidate {
            kind: adapter_kind_from_id(id, adapter),
            adapter_id: Some(id.clone()),
            evidence: AgentEvidence::VisibleChrome,
            signals: identity,
        });
    }
    candidates
}

#[allow(dead_code)]
fn visible_agent_kind_hint(text: &str, adapter: Option<&AgentAdapterConfig>) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    adapter_patterns(adapter, PatternField::Visible)
        .into_iter()
        .find(|pattern| agent_word_pattern_matches_pre_lowered(&lower, pattern))
}

#[allow(dead_code)]
fn visible_agent_match_from_adapters(
    text: &str,
    adapters: impl Iterator<Item = (String, AgentAdapterConfig)>,
) -> Option<(String, AgentKind)> {
    adapters.into_iter().find_map(|(id, adapter)| {
        if !adapter.enabled {
            return None;
        }
        visible_agent_kind_hint(text, Some(&adapter))
            .is_some()
            .then(|| (id.clone(), adapter_kind_from_id(&id, &adapter)))
    })
}

fn visible_model_hint(text: &str, adapter: Option<&AgentAdapterConfig>) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    adapter_patterns(adapter, PatternField::Model)
        .into_iter()
        .find(|pattern| agent_pattern_matches_pre_lowered(&lower, pattern))
}

/// Running markers common to agent CLIs, used when the adapter is unknown or
/// declares none of its own. Private rather than configurable: these are facts
/// about how agent TUIs behave, not preferences.
const GENERIC_AGENT_RUNNING_MARKERS: &[&str] = &[
    "esc to interrupt",
    "press esc to stop",
    "esc to cancel",
    "ctrl+c to interrupt",
    "(interrupt)",
];

/// Spinner glyphs agents lead their working line with. The braille and
/// quadrant cells cover the `ora`/`spinners` family most Node and Go CLIs use.
const AGENT_SPINNER_GLYPHS: &[char] = &[
    '✻', '✽', '✶', '✷', '✳', '✢', '∗', '⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏', '◐', '◓',
    '◑', '◒',
    // Half/full-block braille frames: Antigravity CLI draws `⣽ Working...`
    // with a briandowns-style spinner from the 0x28F0+ range.
    '⣯', '⣟', '⡿', '⢿', '⣻', '⣽', '⣷', '⣾', '⣿',
];

/// How far into a line a spinner glyph may sit and still count.
///
/// The glyph is not reliably the first character: agents draw their status
/// inside a box, so the line arrives as `│ ✻ Working…` or `  ⎿ ✻ …`, and
/// matching only `chars().next()` silently missed every one of those.
const AGENT_SPINNER_SCAN_CHARS: usize = 4;

/// Non-blank lines from the bottom of the screen searched for a status line.
///
/// Sized to clear the docked input strip: `rich_input.dock_rows` plus the
/// separator, the context bar and the mode line already exceed five, which is
/// what the spinner scan used to look at, so the agent's status line sat just
/// outside the window and every working agent read as `Unknown`.
const AGENT_STATUS_TAIL_LINES: usize = 16;

/// How far up the tail a prompt still means "waiting".
///
/// Matches the spinner window rather than sitting below it. Keeping this short
/// looked defensible -- a prompt is only current if it is near the bottom --
/// but the docked input strip pushes the agent's own prompt box just as far up
/// as it pushes the spinner, so a finished agent decayed to `Unknown` the
/// moment it printed a reply long enough to fill the gap.
const AGENT_PROMPT_TAIL_LINES: usize = AGENT_STATUS_TAIL_LINES;

/// Prompts drawn inside a box, as the leading border plus the prompt glyph.
/// Claude Code renders `│ > …`, which no bare-glyph check ever matched.
const AGENT_BOXED_PROMPT_PREFIXES: &[&str] = &["│ >", "│ ❯", "│ ›", "┃ >", "┃ ❯", "┃ ›"];

/// Leading borders of a boxed line, without the prompt glyph that
/// [`AGENT_BOXED_PROMPT_PREFIXES`] pins to it. A dialog draws its options
/// inside the same box, so the caret test has to strip the border first.
const AGENT_BOX_BORDERS: &[&str] = &["│", "┃"];

/// Carets a selection dialog leads its highlighted option with.
const AGENT_CHOICE_CARETS: &[&str] = &["❯", ">", "›"];

/// Key hints a selection dialog prints beneath its options.
///
/// Observed strings only. Claude Code's footer is `Enter to select · Tab/Arrow
/// keys to navigate · Esc to cancel`, which is also where this whole bug came
/// from: `esc to cancel` is a [`GENERIC_AGENT_RUNNING_MARKERS`] entry, so the
/// dialog announced itself as *working*.
const AGENT_CHOICE_HINT_MARKERS: &[&str] = &["to select", "arrow keys", "to cancel", "to confirm"];

/// How long a `Running` status is held after its marker disappears.
const AGENT_RUNNING_GRACE: Duration = Duration::from_secs(3);

/// How recently a pane must have written for its output to count as work.
///
/// Wider than one repaint so a burst that pauses between tool calls still reads
/// as continuous, narrow enough that a finished agent stops looking busy well
/// inside [`AGENT_RUNNING_GRACE`].
const AGENT_OUTPUT_ACTIVITY_WINDOW: Duration = Duration::from_millis(1500);

/// How long a burst of output must have been running before it counts as work.
///
/// A single keystroke echoing back, a cursor report or a one-shot redraw all
/// move the sequence number; only sustained output means something is happening.
const AGENT_OUTPUT_ACTIVITY_MIN_RUN: Duration = Duration::from_millis(400);

/// How long a visible-text or metadata identity may be reused without fresh
/// evidence before it has to be re-earned.
const AGENT_STICKY_VISIBLE_TTL: Duration = Duration::from_secs(30);

/// How long an in-flight herd scan may go unreported before a new one is
/// allowed anyway.
///
/// The scan clears its own marker from the worker's completion callback, so a
/// worker that dies, or a window that never processes the notification, would
/// otherwise suppress every later scan and freeze the whole herd view. The
/// value only has to be longer than a slow scan; OpenCode's store is the
/// pathological case, at hundreds of megabytes. A WSL store is read through
/// the 9p share, where 20 s scans were measured on a slow machine: at 15 s the
/// watchdog started a second scan on top of the first, and each slowed the
/// other.
const HERD_SCAN_WATCHDOG: Duration = Duration::from_secs(60);

/// How long the same spinner-led line may sit on screen before it stops
/// counting as a spinner.
///
/// A live spinner mutates continuously -- the glyph rotates, the elapsed count
/// ticks -- while the summary an agent leaves behind when it finishes is
/// frozen. Motion is the only difference that holds across vendors, so it is
/// what the status decision uses. Trying to out-parse each vendor's summary
/// wording is what let `<glyph> Churned for 1m 22s . done 10:10 AM` read as a
/// live spinner and pin the row at `working` for the rest of the session.
const AGENT_SPINNER_STALE_AFTER: Duration = Duration::from_millis(1200);

/// Infer status from the pane's visible region.
///
/// The previous implementation looked only at the last 20 lines of an up-to-120
/// *logical* line blob. Wrapped agent output collapses dozens of screen rows into
/// one logical line and the docked input strip adds trailing lines, so the
/// running marker routinely fell outside that tail, status went Unknown, and the
/// Stop button disappeared mid-run. The whole visible region is scanned instead:
/// it is the live screen, never scrollback, so a marker found there is current by
/// construction and the input is already bounded.
/// Whether a spinner-led line is the summary left behind after the work ended,
/// rather than a live status line.
///
/// Agents reuse the spinner glyph for both ("✻ Cogitating…" while working,
/// "✻ Cogitated for 2m 40s" once done) and the summary stays on screen, so
/// without this the status never leaves `Running`. The tail after `" for "`
/// being nothing but a duration is what separates them: "Running a tool for
/// the user" carries no digits and is left alone.
fn is_completed_summary_line(line: &str) -> bool {
    let Some((_, rest)) = line.rsplit_once(" for ") else {
        return false;
    };
    // Only the duration itself has to look like a duration. Agents decorate the
    // summary after it -- Claude Code appends `. done 10:10 AM` -- and requiring
    // the *whole* remainder to be digits and unit letters is what let
    // `Churned for 1m 22s . done 10:10 AM` read as a live spinner.
    rest.split_whitespace()
        .next()
        .is_some_and(is_duration_token)
}

/// `12s`, `1m`, `2h`: digits followed by a single unit letter.
///
/// Deliberately strict, so "Running a tool for the user" is still not a
/// summary: `the` is not a duration.
fn is_duration_token(token: &str) -> bool {
    let Some(unit) = token.chars().last() else {
        return false;
    };
    if !matches!(unit, 'h' | 'm' | 's') {
        return false;
    }
    let digits = &token[..token.len() - unit.len_utf8()];
    !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())
}

/// Whether the spinner-led line on screen is actually moving.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SpinnerMotion {
    /// The line changed recently, so something is still drawing it.
    Live,
    /// The same line has been on screen too long to be a spinner.
    Frozen,
}

/// Non-blank lines from the bottom of the visible region, nearest first.
fn agent_status_tail(text: &str) -> Vec<&str> {
    text.lines()
        .rev()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .take(AGENT_STATUS_TAIL_LINES)
        .collect()
}

/// The digit of a numbered option line, e.g. `1. Yes` or `2) No`.
///
/// The digit is returned rather than a bool so a corroborating option can be
/// required to be a *different* one, which is what stops a single stray `1.`
/// from looking like a menu.
fn choice_option_digit(line: &str) -> Option<char> {
    let mut chars = line.chars();
    let digit = chars.next().filter(|c| c.is_ascii_digit())?;
    if !matches!(chars.next(), Some('.') | Some(')')) {
        return None;
    }
    // `1.` with nothing after it is an ordered-list marker in prose, not an
    // option a caret can sit on.
    matches!(chars.next(), Some(' ')).then_some(digit)
}

/// A boxed dialog draws every row as `│ ❯ 1. Yes` / `│   2. No`, so the border
/// comes off before any of the option tests run -- on the corroborating rows as
/// much as on the caret row, which is what a bare `strip_prefix` on the caret
/// alone missed.
fn strip_box_border(line: &str) -> &str {
    AGENT_BOX_BORDERS
        .iter()
        .find_map(|border| line.strip_prefix(border))
        .map_or(line, str::trim_start)
}

/// The option this line's selection caret is sitting on, if it is one.
fn caret_option_digit(line: &str) -> Option<char> {
    let rest = AGENT_CHOICE_CARETS
        .iter()
        .find_map(|caret| strip_box_border(line).strip_prefix(caret))?;
    choice_option_digit(rest.trim_start())
}

/// Whether the tail shows a modal choice dialog: an agent asking the human to
/// pick something, which is the opposite of working.
///
/// Two independent signals are required -- a caret-led numbered option *and*
/// either a second, differently-numbered option or a key-hint line -- because
/// streamed prose containing an ordered list must not read as a prompt.
fn agent_awaiting_choice(tail: &[&str]) -> bool {
    let Some(selected) = tail.iter().find_map(|line| caret_option_digit(line)) else {
        return false;
    };
    tail.iter().any(|line| {
        choice_option_digit(strip_box_border(line)).is_some_and(|digit| digit != selected) || {
            let lower = line.to_ascii_lowercase();
            AGENT_CHOICE_HINT_MARKERS
                .iter()
                .any(|marker| lower.contains(marker))
        }
    })
}

/// [`agent_awaiting_choice`] against a whole visible region.
///
/// The status inference works on the tail it already built; the detection call
/// site needs the same answer to decide whether the reading may be escalated,
/// and re-walking 16 trimmed lines is cheaper than threading a second return
/// value through every caller and test of the inference.
fn visible_text_awaits_choice(text: &str) -> bool {
    agent_awaiting_choice(&agent_status_tail(text))
}

/// The spinner-led line in the pane's status tail, if there is one.
///
/// Shared by the status inference and by the hash the caller carries between
/// frames, so both always agree on which line is being watched.
fn spinner_line(text: &str) -> Option<&str> {
    agent_status_tail(text).into_iter().find(|line| {
        line.chars()
            .take(AGENT_SPINNER_SCAN_CHARS)
            .any(|c| AGENT_SPINNER_GLYPHS.contains(&c))
            && !is_completed_summary_line(line)
    })
}

/// Hash of the spinner-led line, for frame-to-frame comparison.
fn spinner_line_hash(text: &str) -> Option<u64> {
    spinner_line(text).map(visible_text_fingerprint)
}

/// Decide whether the spinner is live, and when it last changed.
///
/// A first sighting counts as motion: an agent that has only just started
/// drawing its spinner must not be held at `Unknown` for a whole window.
fn spinner_motion(
    observed: Option<u64>,
    previous: Option<u64>,
    previous_changed_at: Option<Instant>,
    now: Instant,
    stale_after: Duration,
) -> (SpinnerMotion, Option<Instant>) {
    let Some(observed) = observed else {
        return (SpinnerMotion::Frozen, None);
    };
    let changed_at = match previous {
        Some(previous) if previous == observed => previous_changed_at.unwrap_or(now),
        // Either the line changed, or this is the first one we have seen.
        _ => now,
    };
    let motion = if now.duration_since(changed_at) < stale_after {
        SpinnerMotion::Live
    } else {
        SpinnerMotion::Frozen
    };
    (motion, Some(changed_at))
}

fn infer_agent_status_from_visible_text(
    text: &str,
    adapter: Option<&AgentAdapterConfig>,
    spinner: SpinnerMotion,
    strong_identity: bool,
) -> AgentStatus {
    let tail = agent_status_tail(text);
    // A modal choice dialog is resolved before the two *guessed* running
    // signals below, and is the one documented exception to "running wins over
    // waiting": while a dialog is up the agent's turn is suspended by
    // construction, so it cannot be working. It has to come first because
    // Claude Code's dialog footer -- `Enter to select · Tab/Arrow keys to
    // navigate · Esc to cancel` -- contains `esc to cancel`, itself a
    // `GENERIC_AGENT_RUNNING_MARKERS` entry, so the most unambiguous
    // waiting-on-the-human screen in the product used to read as `Running` and
    // spin for as long as the dialog stood. An adapter's own `running_patterns`
    // still win over it: those are user config, and config beats inference.
    let awaiting_choice = agent_awaiting_choice(&tail);
    // Markers are matched against the whole visible region, not the tail. An
    // agent prints its working line once and then streams tool output below it,
    // so by mid-turn the marker is dozens of lines above the prompt box -- see
    // `status_running_marker_is_found_outside_the_last_twenty_lines`. What
    // bounds this is that the region is now the physical viewport only (see
    // `visible_agent_text`), so scrollback can no longer contribute a marker,
    // and that a transcript turn boundary can overrule the screen entirely.
    let lower = text.to_ascii_lowercase();
    let adapter_markers = adapter
        .map(|adapter| adapter.running_patterns.clone())
        .unwrap_or_default();
    if adapter_markers
        .iter()
        .any(|pattern| agent_pattern_matches_pre_lowered(&lower, pattern))
    {
        return AgentStatus::Running;
    }
    if !awaiting_choice
        && GENERIC_AGENT_RUNNING_MARKERS
            .iter()
            .any(|marker| lower.contains(marker))
    {
        return AgentStatus::Running;
    }
    // A spinner anywhere in the tail counts: agents redraw the spinner and the
    // prompt box independently, so it is not reliably the last line.
    //
    // Neither the glyph nor the wording beside it is evidence of work on its
    // own: the same glyph leads the summary an agent leaves behind when it
    // finishes, and that line stays on screen. `is_completed_summary_line`
    // catches the shapes we know; `spinner` catches the rest, because a line
    // that has not changed in `AGENT_SPINNER_STALE_AFTER` is not a spinner
    // whatever it says.
    if !awaiting_choice && spinner == SpinnerMotion::Live && spinner_line(text).is_some() {
        return AgentStatus::Running;
    }
    // A dialog hides the vendor's own status line, so in practice this and the
    // spinner check above are mutually exclusive; the gate is there for the
    // pane that manages to show both.
    if awaiting_choice {
        return AgentStatus::WaitingForInput;
    }
    // An adapter-declared waiting pattern (e.g. Gemini's "type your message")
    // is checked next, after every `Running` signal and before the generic
    // glyph-based prompt check below. Running must win over waiting for every
    // signal that is a *guess* -- a vendor whose spinner line also happens to
    // contain a waiting phrase should still read as busy -- so this sits
    // strictly after step 3. A modal dialog is the one exception, and it is
    // resolved above rather than here, because it is not a guess. It also
    // has to run *before* the generic glyph check rather than replace it: an
    // adapter that declares nothing here (the common case) must fall through
    // untouched, so the glyph scan remains the floor for every vendor that has
    // not configured `waiting_patterns`.
    if let Some(adapter) = adapter {
        if adapter.waiting_patterns.iter().any(|pattern| {
            tail.iter()
                .take(AGENT_PROMPT_TAIL_LINES)
                .any(|line| agent_pattern_matches(line, pattern))
        }) {
            return AgentStatus::WaitingForInput;
        }
        // Some adapters (OpenCode's input box, say) draw no prompt glyph and no
        // placeholder when idle, so no textual waiting signal exists. If the
        // pane's identity is strong — process or title match, not just visible
        // text that could belong to a pane merely displaying adapter-related
        // output — then a live adapter with nothing to do is waiting for
        // input. Running has already declined above, so a busy pane is never
        // misread; the gate keeps ordinary shell panes out of the queue.
        if adapter.waiting_when_quiet && strong_identity {
            return AgentStatus::WaitingForInput;
        }
    }
    // Otherwise a prompt means it is waiting for input. Agents that box their
    // prompt draw it as `│ > …`, so the bare-glyph check never fired for them.
    let waiting = tail.iter().take(AGENT_PROMPT_TAIL_LINES).any(|line| {
        matches!(*line, "❯" | ">" | "›")
            || line.starts_with("❯ ")
            || line.starts_with("> ")
            || line.starts_with("› ")
            || AGENT_BOXED_PROMPT_PREFIXES
                .iter()
                .any(|prefix| line.starts_with(prefix))
    });
    if waiting {
        return AgentStatus::WaitingForInput;
    }
    AgentStatus::Unknown
}

/// Last useful visible line fallback for vendors without a readable transcript.
/// This keeps Codex/OpenCode/Gemini/Copilot insight useful without pretending
/// that terminal text is structured tool telemetry.
fn visible_agent_activity(text: &str) -> Option<HerdActivity> {
    let line = text
        .lines()
        .rev()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .find(|line| {
            !matches!(*line, "❯" | ">" | "›")
                && !line.starts_with("Esc to ")
                && !line.starts_with("Press Esc")
                && !line.starts_with("? for ")
                && line.chars().count() > 2
        })?;
    let text = line.chars().take(160).collect::<String>();
    Some(HerdActivity {
        current: None,
        recent: vec![HerdEvent {
            // Read time, not event time: we have no idea when this line was
            // printed. Stamping `now` made every pane-derived row permanently
            // fresh, which is what stopped `display_status` ever applying
            // `WORKING_STALE_AFTER` to one.
            at: None,
            kind: HerdEventKind::Assistant,
            content: HerdContent::SingleLine(text),
            tool_use_id: None,
            parent_id: None,
        }],
        subagent_tree: Vec::new(),
    })
}

/// Hold `Running` for a short grace period after its marker vanishes.
///
/// Agent TUIs repaint the spinner asynchronously, so a frame captured between
/// redraws shows neither a running marker nor a prompt. Dropping to `Unknown`
/// there is what made the Stop button flicker. A prompt line or an explicit
/// `agent.status` ends the grace immediately.
/// Whether this reading is too weak to end a run on its own.
///
/// `Unknown` is the obvious case. `WaitingForInput` is the one that mattered in
/// practice: an agent redraws its prompt box between steps of a single turn, so
/// the screen shows a prompt for a frame or two while the agent is still very
/// much working. Ending the run on that made the throbber stop and restart
/// several times through one answer.
fn ends_run_only_after_grace(status: &AgentStatus) -> bool {
    matches!(status, AgentStatus::Unknown | AgentStatus::WaitingForInput)
}

/// Whether the herd's filesystem scan should run now.
///
/// Split out of `kick_agent_herd_scan` so the two ways it can wrongly say "no"
/// -- a fresh cache, and a scan that is still in flight -- are testable. The
/// watchdog is the important half: an in-flight marker that is never cleared
/// used to mean no scan ever ran again, and every disk-derived status froze
/// with it.
pub(crate) fn herd_scan_is_due(
    scan_started_at: Option<Instant>,
    scanned_at: Option<Instant>,
    ttl: Duration,
    watchdog: Duration,
    now: Instant,
) -> bool {
    let scan_in_flight =
        scan_started_at.is_some_and(|started_at| now.duration_since(started_at) < watchdog);
    if scan_in_flight {
        return false;
    }
    let cache_is_fresh = scanned_at.is_some_and(|scanned_at| now.duration_since(scanned_at) < ttl);
    !cache_is_fresh
}

/// Whether a scan that began at `scan_started` may replace the one whose
/// result is on screen, which began at `current`.
///
/// Not "the last to land wins": once the watchdog has given up on a scan and
/// started another, the abandoned one can still land, later and with older
/// data.
fn session_scan_supersedes(current: Option<Instant>, scan_started: Instant) -> bool {
    current.map_or(true, |current| scan_started >= current)
}

/// WSL distros the session menus read: every distro an agent is known to
/// run in, not only those with a live pane (see
/// `wsl_paths::remember_session_distros`).
fn session_scan_distros(
    live: impl IntoIterator<Item = String>,
    probe_found: impl IntoIterator<Item = String>,
    configured: Option<String>,
    remembered: impl IntoIterator<Item = String>,
) -> HashSet<String> {
    live.into_iter()
        .chain(probe_found)
        .chain(configured)
        .chain(remembered)
        .filter(|distro| !distro.is_empty())
        .collect()
}

/// Whether a cached detection may be returned without re-reading the pane.
///
/// An entry whose status is *held* -- by the grace, or by an activity
/// escalation -- never qualifies, however unchanged the screen is. A finished
/// agent stops redrawing, so its content fingerprint stops moving; served from
/// the fast path, the held `Running` would be handed back forever and the
/// throbber would spin for the rest of the session. The held entry has to be
/// re-derived so the grace, and the activity window behind an escalation, can
/// expire.
fn agent_detection_cache_hit(
    entry: &AgentDetectionCacheEntry,
    key: &AgentDetectionCacheKey,
) -> bool {
    entry.key == *key && !entry.status_held
}

/// Whether a detection has to be re-derived rather than cached against its
/// screen content.
///
/// Two ways a status outlives the screen it was read from. The grace holds a
/// `Running` whose marker has gone (`status != fresh`), and an activity signal
/// promotes a weak reading to `Running` on evidence the screen never carried
/// (`escalated`). Both expire on a clock, so both need another look; only a
/// status the current screen actually says may be pinned to that screen.
fn status_must_be_rederived(
    status: &AgentStatus,
    fresh_status: &AgentStatus,
    activity_escalated: bool,
) -> bool {
    status != fresh_status || activity_escalated
}

fn stabilize_agent_status(
    fresh: AgentStatus,
    previous: Option<AgentStatus>,
    previous_at: Option<Instant>,
    now: Instant,
    grace: Duration,
) -> AgentStatus {
    if !ends_run_only_after_grace(&fresh) {
        return fresh;
    }
    let was_running = matches!(
        previous,
        Some(AgentStatus::Running) | Some(AgentStatus::Streaming)
    );
    let within_grace = previous_at.is_some_and(|at| now.duration_since(at) < grace);
    if was_running && within_grace {
        return previous.unwrap_or(fresh);
    }
    fresh
}

/// Whether a pane's recent output amounts to work in progress.
///
/// `changed_at` is when the pane's sequence number last moved; `active_since` is
/// when the current burst started. Both `None` means the pane has written
/// nothing since it was first sampled.
fn output_activity_is_busy(
    changed_at: Option<Instant>,
    active_since: Option<Instant>,
    now: Instant,
    window: Duration,
    min_run: Duration,
) -> bool {
    let (Some(changed_at), Some(active_since)) = (changed_at, active_since) else {
        return false;
    };
    if now.duration_since(changed_at) >= window {
        return false;
    }
    changed_at.duration_since(active_since) >= min_run
}

/// Promote an inferred status to `Running` when something other than the screen
/// says the agent is working.
///
/// The screen is the weakest of the three signals: an agent redraws its prompt
/// box between steps of one turn, and a subagent can work for minutes without
/// the parent printing anything at all. Both cases used to read as
/// `WaitingForInput`, which stopped the throbber -- and because a stopped
/// throbber schedules no frame, it stopped every other sidebar animation with
/// it.
///
/// Deliberately only ever escalates, and never touches `Exited`: a dead pane
/// must not spin however recently it wrote its last line -- nor a pane holding a
/// dialog open, which is the one waiting reading that is not a guess.
fn escalate_agent_status(
    inferred: AgentStatus,
    output_busy: bool,
    subagent_working: bool,
    awaiting_choice: bool,
) -> AgentStatus {
    if agent_is_working(&inferred) || inferred == AgentStatus::Exited {
        return inferred;
    }
    // A modal dialog is not the weak signal this function exists to correct. A
    // working subagent cannot answer the question for the human, and the burst
    // of output that paints the dialog is the dialog appearing, not work
    // continuing -- so neither may promote it back to `Running`. Same reasoning
    // as `agent_herd::promote_awaiting_human`, which also grants no subagent
    // exemption.
    if awaiting_choice {
        return inferred;
    }
    if subagent_working {
        return AgentStatus::Running;
    }
    if output_busy
        && matches!(
            inferred,
            AgentStatus::Unknown | AgentStatus::WaitingForInput
        )
    {
        return AgentStatus::Running;
    }
    inferred
}

/// Hash of a pane's OSC 7501 records for the detection cache key; 0 when it
/// holds none, so a pane that never reports keys exactly as before.
fn program_status_fingerprint(status: &wezterm_term::ProgramStatus) -> u64 {
    use std::hash::{Hash, Hasher};
    if status.is_empty() {
        return 0;
    }
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    status.hash(&mut hasher);
    hasher.finish().max(1)
}

/// What a program's OSC 7501 records say about its status, when it reported
/// any.
///
/// The root record is the program itself; child records are its subagents
/// and background tasks (Claude Code reports one per running background
/// agent and clears it when the agent finishes). A child that is working or
/// blocked keeps the program `Running` even when the root sits idle at its
/// prompt -- that is a parent whose own turn ended while the work it started
/// goes on. Only a blocked root outranks it: the human is the bottleneck,
/// whatever the children are doing.
fn program_status_reading(status: &wezterm_term::ProgramStatus) -> Option<AgentStatus> {
    use wezterm_term::ProgramState;
    if status.is_empty() {
        return None;
    }
    let root = status.root().map(|record| record.state);
    if root == Some(ProgramState::Blocked) {
        return Some(AgentStatus::WaitingForInput);
    }
    if root == Some(ProgramState::Working) || status.children().any(|(_, child)| child.is_live()) {
        return Some(AgentStatus::Running);
    }
    match root {
        // At rest, finished but unseen, or failed: the agent waits on the
        // human either way.
        Some(ProgramState::Idle | ProgramState::Done | ProgramState::Error) => {
            Some(AgentStatus::WaitingForInput)
        }
        // Only finished children and no root: nothing about the program
        // itself, so let the screen decide.
        _ => None,
    }
}

/// Whether an established identity may be replaced by a fresh candidate.
///
/// Stronger evidence switches immediately; equal-or-weaker evidence must agree
/// twice in a row. Without this, a pane whose title changes every turn re-rolls
/// its identity from whatever brand token the new title happens to contain,
/// which is what made a Claude pane flip to Codex and back.
fn agent_identity_switch_allowed(
    established: Option<(&str, AgentEvidence)>,
    candidate_id: Option<&str>,
    candidate_evidence: AgentEvidence,
    agreements: u32,
) -> bool {
    let Some((established_id, established_evidence)) = established else {
        return true;
    };
    if candidate_id == Some(established_id) {
        return true;
    }
    candidate_evidence < established_evidence || agreements >= 2
}

fn should_load_visible_agent_text(
    strongest: Option<AgentEvidence>,
    detect_processes: bool,
    explicit_status: Option<&str>,
) -> bool {
    if !detect_processes {
        return false;
    }
    // Loaded for status whenever the pane does not publish one, and for identity
    // *arbitration* whenever the best evidence so far is weak — a bare title
    // token must not outvote the running agent's own chrome.
    explicit_status.is_none()
        || matches!(
            strongest,
            None | Some(AgentEvidence::TitleToken)
                | Some(AgentEvidence::TitlePhrase)
                | Some(AgentEvidence::Metadata)
        )
}

fn waiting_notification_update(
    enabled: bool,
    current_status: AgentStatus,
    previous_status: Option<AgentStatus>,
    previous_wait_notification: Option<Instant>,
    now: Instant,
) -> (bool, Option<Instant>) {
    if current_status != AgentStatus::WaitingForInput {
        return (false, None);
    }

    let transitioned_to_waiting = previous_status != Some(AgentStatus::WaitingForInput);
    let throttle_allows = previous_wait_notification
        .map(|last| now.duration_since(last) >= WAITING_NOTIFICATION_THROTTLE)
        .unwrap_or(true);
    let should_notify = enabled && transitioned_to_waiting && throttle_allows;
    let last_wait_notification = if should_notify {
        Some(now)
    } else {
        previous_wait_notification
    };

    (should_notify, last_wait_notification)
}

fn visible_text_fingerprint(text: &str) -> u64 {
    text.bytes().fold(0xcbf29ce484222325, |hash, byte| {
        (hash ^ byte as u64).wrapping_mul(0x100000001b3)
    })
}

impl crate::TermWindow {
    pub fn sidebar_is_active(&self) -> bool {
        self.show_tab_bar && self.config.sidebar_enabled
    }

    pub fn sidebar_width(&self) -> usize {
        if !self.sidebar_is_active() {
            0
        } else if self.config.sidebar_auto_hide && !self.sidebar_auto_hide_open {
            self.sidebar_collapsed_width()
        } else {
            self.sidebar_expanded_width()
        }
    }

    fn sidebar_expanded_width(&self) -> usize {
        // A manual drag-resize is an explicit physical-pixel choice by the
        // user, so it is kept verbatim; only the configured default scales.
        match self.sidebar_drag_width {
            Some(w) => w.max(self.sidebar_collapsed_width()),
            None => sidebar_expanded_width_for_config(&self.config, self.dimensions.dpi as f64),
        }
    }

    pub fn sidebar_collapsed_width(&self) -> usize {
        sidebar_collapsed_width_for_config(&self.config, self.dimensions.dpi as f64)
    }

    pub fn sidebar_reserved_width(&self) -> usize {
        if !self.sidebar_is_active() {
            0
        } else if let Some((item, _)) = self.dragging.as_ref() {
            match item.item_type {
                UIItemType::SidebarResize { start_width } => start_width,
                _ => self.sidebar_width(),
            }
        } else if self.config.sidebar_auto_hide {
            self.sidebar_collapsed_width()
        } else {
            self.sidebar_width()
        }
    }

    pub(crate) fn update_sidebar_auto_hide_state(&mut self) -> bool {
        let was_open = self.sidebar_auto_hide_open;
        let expanded = self.sidebar_expanded_width();
        let now_open = self.sidebar_auto_hide_should_open(expanded, was_open);
        if now_open {
            if !was_open {
                self.sidebar_auto_hide_open = true;
                self.quad_generation += 1;
            }
            self.sidebar_auto_hide_close_after = None;
            return !was_open;
        }

        if was_open {
            return self.schedule_sidebar_auto_hide_close();
        }

        self.sidebar_auto_hide_close_after = None;
        false
    }

    pub(crate) fn schedule_sidebar_auto_hide_close(&mut self) -> bool {
        if !self.sidebar_is_active()
            || !self.config.sidebar_auto_hide
            || !self.sidebar_auto_hide_open
        {
            self.sidebar_auto_hide_close_after = None;
            return false;
        }

        let now = Instant::now();
        if AUTO_HIDE_COLLAPSE_DELAY_MS == 0 {
            self.sidebar_auto_hide_open = false;
            self.sidebar_auto_hide_close_after = None;
            self.quad_generation += 1;
            return true;
        }

        if let Some(close_after) = self.sidebar_auto_hide_close_after {
            if now >= close_after {
                self.sidebar_auto_hide_open = false;
                self.sidebar_auto_hide_close_after = None;
                self.quad_generation += 1;
                return true;
            }
            self.sidebar_wants_animation.set(true);
            *self.has_animation.borrow_mut() = Some(close_after);
            return false;
        }

        let close_after = now + Duration::from_millis(AUTO_HIDE_COLLAPSE_DELAY_MS);
        self.sidebar_auto_hide_close_after = Some(close_after);
        self.sidebar_wants_animation.set(true);
        *self.has_animation.borrow_mut() = Some(close_after);
        true
    }

    fn settle_sidebar_auto_hide_close(&mut self) {
        if !self.sidebar_is_active() || !self.config.sidebar_auto_hide {
            self.sidebar_auto_hide_close_after = None;
            return;
        }

        let Some(close_after) = self.sidebar_auto_hide_close_after else {
            return;
        };

        if Instant::now() >= close_after {
            if self.sidebar_auto_hide_open {
                self.sidebar_auto_hide_open = false;
                self.quad_generation += 1;
            }
            self.sidebar_auto_hide_close_after = None;
        } else {
            self.sidebar_wants_animation.set(true);
            *self.has_animation.borrow_mut() = Some(close_after);
        }
    }

    /// Whether a mouse-leave should collapse the open auto-hide sidebar.
    ///
    /// Windows only keeps it open: with resize-only decorations the OS turns a
    /// strip along the window's left and top edges into non-client resize
    /// area, so pushing the pointer from the sidebar to the screen edge
    /// "leaves" the window — and since `nc_mouse_move` forwards nothing from
    /// that strip, no later event would reopen it. The next in-window move, or
    /// losing focus with the pointer outside, closes it normally.
    pub(crate) fn sidebar_leave_collapses(&self, last_x: Option<isize>) -> bool {
        if !cfg!(windows) {
            return true;
        }
        let border = self.get_os_border();
        sidebar_leave_collapses(
            last_x,
            self.dimensions.pixel_width as isize,
            border.left.get() as isize,
            border.right.get() as isize,
            self.sidebar_expanded_width() as isize + AUTO_HIDE_RETAIN_SLOP,
            self.config.sidebar_position,
        )
    }

    fn sidebar_auto_hide_should_open(&self, expanded: usize, was_open: bool) -> bool {
        if !self.sidebar_is_active() || !self.config.sidebar_auto_hide {
            return false;
        }

        if let Some((item, _)) = self.dragging.as_ref() {
            if matches!(
                item.item_type,
                UIItemType::SidebarResize { .. }
                    | UIItemType::SidebarScrollThumb
                    | UIItemType::SidebarTab { .. }
            ) {
                return true;
            }
        }

        let Some(event) = &self.current_mouse_event else {
            return false;
        };

        let border = self.get_os_border();
        let x = event.coords.x;
        let y = event.coords.y;
        let top = border.top.get() as isize;
        let bottom = self
            .dimensions
            .pixel_height
            .saturating_sub(border.bottom.get()) as isize;
        if y < top || y >= bottom {
            return false;
        }

        let collapsed = self.sidebar_collapsed_width() as isize;
        let expanded = expanded as isize;
        let reveal_width = collapsed + AUTO_HIDE_HOVER_SLOP;
        let retain_width = if was_open {
            expanded + AUTO_HIDE_RETAIN_SLOP
        } else {
            reveal_width
        };
        match self.config.sidebar_position {
            SidebarPosition::Left => {
                let left = border.left.get() as isize;
                x >= left && x <= left + retain_width
            }
            SidebarPosition::Right => {
                let right = self
                    .dimensions
                    .pixel_width
                    .saturating_sub(border.right.get()) as isize;
                x <= right && x >= right - retain_width
            }
        }
    }

    fn sidebar_metadata_rows_enabled(&self) -> bool {
        self.config.sidebar_tab_hover_details
            && matches!(
                self.config.sidebar_tab_density,
                SidebarTabDensity::Comfortable
            )
    }

    fn agent_adapter_enabled(&self, kind: &AgentKind) -> bool {
        let id = kind.config_key();
        self.agent_adapter_config_by_id(id)
            .map(|adapter| adapter.enabled)
            .unwrap_or(true)
    }

    fn agent_adapter_config_by_id(&self, id: Option<&str>) -> Option<AgentAdapterConfig> {
        let id = id?;
        let base = built_in_agent_adapters().get(id);
        let configured = self.config.agent_ui.adapters.get(id);
        match (base, configured) {
            (Some(base), Some(configured)) => Some(merge_agent_adapter_config(base, configured)),
            (Some(base), None) => Some(base.clone()),
            (None, Some(configured)) => Some(configured.clone()),
            (None, None) => None,
        }
    }

    fn merged_agent_adapters(&self) -> Arc<Vec<(String, AgentAdapterConfig)>> {
        let gen = self.config.generation();
        {
            let cached = self.adapter_cache.borrow();
            if let Some((cached_gen, ref adapters)) = *cached {
                if cached_gen == gen {
                    return Arc::clone(adapters);
                }
            }
        }
        let mut adapters = Vec::new();
        for id in DEFAULT_AGENT_ADAPTER_IDS {
            if let Some(base) = built_in_agent_adapters().get(id) {
                let adapter = self
                    .config
                    .agent_ui
                    .adapters
                    .get(id)
                    .map(|configured| merge_agent_adapter_config(base, configured))
                    .unwrap_or_else(|| base.clone());
                adapters.push((id.to_string(), adapter));
            }
        }
        for (id, adapter) in &self.config.agent_ui.adapters {
            if !DEFAULT_AGENT_ADAPTER_IDS.contains(&id.as_str()) {
                adapters.push((id.clone(), adapter.clone()));
            }
        }
        let result = Arc::new(adapters);
        *self.adapter_cache.borrow_mut() = Some((gen, Arc::clone(&result)));
        result
    }

    /// Installed agents offered by the sidebar launcher, in merged-adapter
    /// order (built-ins first, so Claude leads by default).
    ///
    /// Building this probes `$PATH` with filesystem metadata calls, so the
    /// result is cached per config generation and must never be rebuilt per
    /// frame.
    pub fn agent_launcher_entries(&self) -> Arc<Vec<AgentLauncherEntry>> {
        let gen = self.config.generation();
        let wsl_hits = self.wsl_agent_hits();
        let probed_at = self.wsl_agent_probe_stamp();
        {
            let cached = self.launcher_cache.borrow();
            if let Some((cached_gen, cached_probe, ref entries)) = *cached {
                if cached_gen == gen && cached_probe == probed_at {
                    return Arc::clone(entries);
                }
            }
        }

        let mut entries = Vec::new();
        if self.config.agent_ui.enabled && self.config.agent_ui.launcher.enabled {
            for (id, adapter) in self.merged_agent_adapters().iter() {
                if !adapter.enabled {
                    continue;
                }
                let Some(argv) = adapter.launch_command.as_ref() else {
                    continue;
                };
                let Some(program) = argv.first() else {
                    continue;
                };
                // Availability is the whole discovery mechanism: an agent the
                // user has not installed simply never appears in the UI. The
                // resolved absolute path is what gets spawned — see
                // `resolve_command_path`. On Windows, a CLI installed only
                // inside a WSL distro (see `wsl_agent_hits`) launches in that
                // distro's domain, through the shell that found it.
                let mut launch_domain = adapter.launch_domain.clone();
                let argv = if let Some(resolved) = resolve_command_path(program) {
                    let Some(argv) = spawnable_argv(&resolved, argv.clone()) else {
                        continue;
                    };
                    argv
                } else if let Some(hit) = wsl_hits.get(program.trim()) {
                    let wrapped = wsl_paths::launch_wrap(argv.clone());
                    match self.wsl_domain_name_for_distro(&hit.distro) {
                        Some(domain) => {
                            launch_domain.get_or_insert(domain);
                            wrapped
                        }
                        // No registered domain opens that distro (a
                        // hand-written `wsl_domains` that leaves it out):
                        // reach it through `wsl.exe` from the local domain
                        // rather than hide an agent that is installed.
                        None if launch_domain.is_none() => {
                            launch_domain = Some("local".to_string());
                            wsl_paths::wsl_exec_argv(&hit.distro, wrapped)
                        }
                        None => continue,
                    }
                } else {
                    continue;
                };
                let kind = adapter_kind_from_id(id, adapter);
                entries.push(AgentLauncherEntry {
                    adapter_id: id.clone(),
                    label: adapter_label(adapter, id),
                    short_label: adapter_short_label(Some(adapter), &kind),
                    color: adapter_color(Some(adapter), &kind),
                    launch_domain,
                    argv,
                });
            }
        }

        let result = Arc::new(entries);
        *self.launcher_cache.borrow_mut() = Some((gen, probed_at, Arc::clone(&result)));
        result
    }

    fn wsl_agent_probe_stamp(&self) -> Option<Instant> {
        self.wsl_agent_probe
            .borrow()
            .as_ref()
            .map(|(probed_at, _, _)| *probed_at)
    }

    /// Every program an enabled adapter may launch, resume or attach with.
    fn wsl_agent_probe_programs(&self) -> Vec<String> {
        let mut programs: Vec<String> = self
            .merged_agent_adapters()
            .iter()
            .filter(|(_, adapter)| adapter.enabled)
            .flat_map(|(_, adapter)| {
                [
                    adapter.launch_command.as_ref(),
                    adapter.resume_command.as_ref(),
                    adapter.resume_latest_command.as_ref(),
                    adapter.attach_command.as_ref(),
                ]
            })
            .flatten()
            .filter_map(|argv| argv.first())
            .map(|program| program.trim().to_string())
            // A template or a path is not something `command -v` can find.
            .filter(|program| !program.is_empty() && !program.contains(['{', '/', '\\']))
            .collect();
        programs.sort();
        programs.dedup();
        programs
    }

    /// Agent CLIs installed inside WSL, as last probed. Always empty off
    /// Windows.
    ///
    /// Never blocks: a missing, stale or outdated result kicks one background
    /// probe and this returns what it has, so a WSL-only agent appears a few
    /// seconds after startup instead of freezing the first paint. Not-found
    /// answers expire with the TTL rather than sticking until a config reload.
    pub(crate) fn wsl_agent_hits(&self) -> Arc<HashMap<String, wsl_paths::WslAgentHit>> {
        if !cfg!(windows) || !self.config.agent_ui.enabled {
            return Arc::default();
        }
        let programs = self.wsl_agent_probe_programs();
        let (probed_at, current) = match self.wsl_agent_probe.borrow().as_ref() {
            Some((probed_at, probed, hits)) => {
                // Asked about different programs (config changed): the old
                // answer does not cover them.
                let probed_at = (*probed == programs).then_some(*probed_at);
                (probed_at, Arc::clone(hits))
            }
            None => (None, Arc::default()),
        };
        if herd_scan_is_due(
            self.wsl_agent_probe_started_at.get(),
            probed_at,
            WSL_AGENT_PROBE_TTL,
            WSL_AGENT_PROBE_WATCHDOG,
            Instant::now(),
        ) {
            self.kick_wsl_agent_probe(programs);
        }
        current
    }

    fn kick_wsl_agent_probe(&self, programs: Vec<String>) {
        let Some(window) = self.window.clone() else {
            return;
        };
        // Usernames pinned in `wsl_domains`, so the probe sees the same
        // account the launched pane will run as.
        let users: HashMap<String, String> = wsl_paths::wsl_domains(&self.config)
            .into_iter()
            .filter_map(|domain| {
                let user = domain.username?;
                let distro = domain.distribution.unwrap_or(domain.name);
                Some((distro, user))
            })
            .collect();
        self.wsl_agent_probe_started_at.set(Some(Instant::now()));
        let future = promise::spawn::spawn_into_new_thread(move || {
            // Loaded fresh here, with running state, rather than from
            // `wsl_paths::cached_distros`, whose state may not be known yet
            // on a cold start: the probe must know what is running to avoid
            // booting distros.
            let started = Instant::now();
            let (distros, listed) = match wsl_paths::load_distros_with_state() {
                Ok(distros) => (distros, true),
                Err(err) => {
                    log::info!("wsl agent probe: could not list distros: {err:#}");
                    (vec![], false)
                }
            };
            if !distros.is_empty() {
                let names: Vec<String> = distros
                    .iter()
                    .map(|distro| {
                        let mut name = distro.name.clone();
                        if distro.is_default {
                            name.push_str(" (default)");
                        }
                        if distro.is_running() {
                            name.push_str(" (running)");
                        }
                        name
                    })
                    .collect();
                log::info!(
                    "wsl agent probe: asking {} for {} programs",
                    names.join(", "),
                    programs.len()
                );
            }
            let hits = wsl_paths::probe_wsl_agents(&distros, &users, &programs);
            if !distros.is_empty() {
                log::info!(
                    "wsl agent probe: done in {:?}, {} found",
                    started.elapsed(),
                    hits.len()
                );
            }
            window.notify(TermWindowNotif::Apply(Box::new(move |term_window| {
                term_window.wsl_agent_probe_started_at.set(None);
                // No distro list says nothing about what is installed: keep
                // the last answer for the same programs rather than publish
                // an empty one for a whole TTL.
                let previous = term_window
                    .wsl_agent_probe
                    .borrow()
                    .as_ref()
                    .filter(|(_, probed, _)| *probed == programs)
                    .map(|(_, _, hits)| Arc::clone(hits));
                let hits = match previous {
                    Some(previous) if !listed => previous,
                    _ => Arc::new(hits),
                };
                *term_window.wsl_agent_probe.borrow_mut() = Some((Instant::now(), programs, hits));
                term_window.launcher_cache.borrow_mut().take();
                if let Some(window) = term_window.window.as_ref() {
                    window.invalidate();
                }
            })));
            Ok::<(), anyhow::Error>(())
        });
        promise::spawn::spawn(async move {
            if let Err(err) = future.await {
                log::error!("wsl agent probe failed: {err:#}");
            }
        })
        .detach();
    }

    /// Name of the registered domain that opens `distro`.
    pub(crate) fn wsl_domain_name_for_distro(&self, distro: &str) -> Option<String> {
        wsl_paths::wsl_domains(&self.config)
            .into_iter()
            .find(|domain| domain.distribution.as_deref().unwrap_or(&domain.name) == distro)
            .map(|domain| domain.name)
            .filter(|name| self.domain_is_registered(name))
    }

    /// `command` (a resume or attach template) resolved for spawning: on this
    /// machine when its program is installed here, else inside the WSL distro
    /// that has it, together with the domain it must spawn into.
    fn resolve_agent_command_anywhere(
        &self,
        command: Option<&Vec<String>>,
        values: &AgentActionTemplateValues,
    ) -> Option<(Vec<String>, Option<SpawnTabDomain>)> {
        if let Some(argv) = resolve_agent_command(command, values) {
            return Some((argv, None));
        }
        self.resolve_agent_command_in_distro(command, values, None)
    }

    /// `command` resolved inside a WSL distro that has its program: `distro`
    /// when given, else whichever distro the probe found it in.
    fn resolve_agent_command_in_distro(
        &self,
        command: Option<&Vec<String>>,
        values: &AgentActionTemplateValues,
        distro: Option<&str>,
    ) -> Option<(Vec<String>, Option<SpawnTabDomain>)> {
        let argv = expand_agent_command(command, values)?;
        let hits = self.wsl_agent_hits();
        let Some(hit) = hits
            .get(argv.first()?.trim())
            .filter(|hit| distro.map_or(true, |distro| hit.distro.eq_ignore_ascii_case(distro)))
        else {
            // The probe keeps one distro per program, so a CLI installed in two
            // distros is only "found" in one of them. A session recorded in the
            // other is proof enough that its CLI is there too: reach it through
            // that distro's domain, started as from a login shell.
            let distro = distro?;
            let domain = self.wsl_domain_name_for_distro(distro)?;
            return Some((
                wsl_paths::launch_wrap(argv),
                Some(SpawnTabDomain::DomainName(domain)),
            ));
        };
        let wrapped = wsl_paths::launch_wrap(argv);
        Some(match self.wsl_domain_name_for_distro(&hit.distro) {
            Some(domain) => (wrapped, Some(SpawnTabDomain::DomainName(domain))),
            // See `agent_launcher_entries`: no domain opens that distro, so
            // go through `wsl.exe` from the local domain.
            None => (
                wsl_paths::wsl_exec_argv(&hit.distro, wrapped),
                Some(SpawnTabDomain::DomainName("local".to_string())),
            ),
        })
    }

    /// The resume command for a session recorded under `origin`.
    ///
    /// A session found inside a WSL distro resumes inside that distro even when
    /// the CLI is also installed on this machine: the host install keeps its
    /// own session store and has never heard of it. Only when the distro's CLI
    /// is not (yet) known does it fall back to wherever the CLI is.
    fn resolve_agent_resume_anywhere(
        &self,
        adapter: &AgentAdapterConfig,
        values: &AgentActionTemplateValues,
        origin: &SessionOrigin,
    ) -> Option<(Vec<String>, Option<SpawnTabDomain>)> {
        let command = agent_resume_template(adapter, values);
        if let Some(distro) = origin.distro() {
            if let Some(found) = self.resolve_agent_command_in_distro(command, values, Some(distro))
            {
                return Some(found);
            }
        }
        self.resolve_agent_command_anywhere(command, values)
    }

    fn resolve_agent_attach_anywhere(
        &self,
        adapter: &AgentAdapterConfig,
        values: &AgentActionTemplateValues,
    ) -> Option<(Vec<String>, Option<SpawnTabDomain>)> {
        self.resolve_agent_command_anywhere(adapter.attach_command.as_ref(), values)
    }

    /// Pre-registered SSH connections offered by the sidebar SSH quick-launch
    /// dropdown.
    ///
    /// The rows themselves are built by `tgz_ssh_hosts::build_entries`, which
    /// documents what each transport's row carries and which rows are
    /// dropped.
    ///
    /// Building this probes `$PATH`, so the result is cached and must never
    /// be rebuilt per frame — same pattern as `agent_launcher_entries`. The
    /// cache key is the config generation plus the host list's epoch: the
    /// ssh config is parsed on a worker thread (`tgz_ssh_hosts::ssh_hosts`),
    /// never here.
    pub fn ssh_quick_launch_entries(&self) -> Arc<Vec<SshQuickLaunchEntry>> {
        use crate::termwindow::tgz_ssh_hosts;
        let gen = self.config.generation();
        // The ssh config is parsed off this thread; the epoch says when a
        // refresh changed the host list under an unchanged config.
        let epoch = tgz_ssh_hosts::ssh_hosts_epoch(&self.config);
        {
            let cached = self.ssh_launcher_cache.borrow();
            if let Some((cached_gen, cached_epoch, ref entries)) = *cached {
                if cached_gen == gen && cached_epoch == epoch {
                    return Arc::clone(entries);
                }
            }
        }

        let hosts = tgz_ssh_hosts::ssh_hosts(&self.config);
        let result = Arc::new(tgz_ssh_hosts::build_entries(
            &hosts,
            &resolve_command_path,
            &self.ssh_recent_hosts,
            &self.ssh_host_transports,
        ));
        *self.ssh_launcher_cache.borrow_mut() = Some((gen, epoch, Arc::clone(&result)));
        result
    }

    /// Shells and domains offered by the new-tab dropdown.
    ///
    /// Probing for shells walks `$PATH` and stats files, so like
    /// `agent_launcher_entries` this is cached per config generation. It is
    /// only called while the menu is open, so a closed menu costs nothing.
    pub fn new_tab_menu_entries(&self) -> Arc<Vec<NewTabMenuEntry>> {
        let gen = self.config.generation();
        {
            let cached = self.new_tab_menu_cache.borrow();
            if let Some((cached_gen, ref entries)) = *cached {
                if cached_gen == gen {
                    return Arc::clone(entries);
                }
            }
        }

        let mut entries: Vec<NewTabMenuEntry> = Vec::new();
        let menu = &self.config.new_tab_menu;

        if menu.enabled {
            if menu.show_shells {
                for (label, argv) in discovered_shells() {
                    entries.push(NewTabMenuEntry {
                        label,
                        target: NewTabTarget::Program(argv),
                        group: 0,
                    });
                }
            }

            if menu.show_domains {
                for domain in Mux::get().iter_domains() {
                    if !domain.spawnable() {
                        continue;
                    }
                    let name = domain.domain_name().to_string();
                    // `domain_label()` is async and paint cannot await, so the
                    // name is the label. Strip the WSL: prefix so a distro
                    // reads like the shell entries beside it.
                    let label = name
                        .strip_prefix("WSL:")
                        .map(str::to_string)
                        .unwrap_or_else(|| name.clone());
                    entries.push(NewTabMenuEntry {
                        label,
                        target: NewTabTarget::Domain(name),
                        group: 1,
                    });
                }
            }

            if menu.show_launch_menu {
                for item in &self.config.launch_menu {
                    let argv = match item.args.as_ref() {
                        Some(args) if !args.is_empty() => args.clone(),
                        // A launch_menu entry with no args means "the default
                        // shell", which the plain + button already covers.
                        _ => continue,
                    };
                    entries.push(NewTabMenuEntry {
                        label: item.label.clone().unwrap_or_else(|| argv.join(" ")),
                        target: NewTabTarget::Program(argv),
                        group: 2,
                    });
                }
            }
        }

        let result = Arc::new(entries);
        *self.new_tab_menu_cache.borrow_mut() = Some((gen, Arc::clone(&result)));
        result
    }

    /// Open a new tab from a dropdown row, carrying the current directory
    /// across a domain change where that is meaningful.
    pub fn spawn_new_tab_menu_entry(&mut self, index: usize) {
        let Some(entry) = self.new_tab_menu_entries().get(index).cloned() else {
            return;
        };
        let (domain, args) = match entry.target {
            NewTabTarget::Domain(name) => (SpawnTabDomain::DomainName(name), None),
            NewTabTarget::Program(argv) => (SpawnTabDomain::CurrentPaneDomain, Some(argv)),
        };
        let cwd = crate::termwindow::composer::active_pane_cwd(self)
            .and_then(|cwd| self.translate_cwd_for_domain(PathBuf::from(cwd), &domain));
        self.spawn_command(
            &SpawnCommand {
                label: Some(entry.label),
                args,
                cwd,
                domain,
                ..Default::default()
            },
            SpawnWhere::NewTab,
        );
    }

    /// Spawn a sidebar SSH quick-launch entry into a new tab.
    ///
    /// `WezTerm`/`Ssh` transports route through the registered mux domain
    /// (`SpawnTabDomain::DomainName`); `Mosh`/`Et` bypass the mux and run as a
    /// plain shell command in the local domain. The cwd translation that the
    /// new-tab menu applies is skipped for mosh/et: the remote path is opaque
    /// to the local mux and the transport owns its own working directory.
    pub fn spawn_ssh_quick_launch_entry(&mut self, domain_name: &str) {
        let Some(entry) = self
            .ssh_quick_launch_entries()
            .iter()
            .find(|e| e.domain_name == domain_name)
            .cloned()
        else {
            return;
        };
        self.ssh_recent_hosts = crate::termwindow::tgz_ssh_hosts::record_recent(
            &self.ssh_recent_hosts,
            &entry.domain_name,
        );
        crate::termwindow::tgz_ui_state::save_ssh_recent_hosts(&self.ssh_recent_hosts);
        // The row order depends on the recents.
        *self.ssh_launcher_cache.borrow_mut() = None;
        let (domain, args, cwd) = match entry.transport {
            // A host made with "New SSH connection" carries its command,
            // ssh included: run it like mosh and et below.
            _ if !entry.argv.is_empty() => (
                SpawnTabDomain::DomainName("local".to_string()),
                Some(entry.argv),
                None,
            ),
            config::SshTransport::WezTerm | config::SshTransport::Ssh => {
                let domain = SpawnTabDomain::DomainName(entry.domain_name.clone());
                let cwd = crate::termwindow::composer::active_pane_cwd(self)
                    .and_then(|cwd| self.translate_cwd_for_domain(PathBuf::from(cwd), &domain));
                (domain, None, cwd)
            }
            // Local-domain shell command; no cwd translation. Custom lands
            // here too: the argv is opaque to the mux, so it runs in `local`
            // exactly like mosh/et.
            config::SshTransport::Mosh
            | config::SshTransport::Et
            | config::SshTransport::Custom => (
                SpawnTabDomain::DomainName("local".to_string()),
                Some(entry.argv),
                None,
            ),
        };
        self.spawn_command(
            &SpawnCommand {
                label: Some(entry.label),
                args,
                cwd,
                domain,
                ..Default::default()
            },
            SpawnWhere::NewTab,
        );
    }

    /// The agent launched by a plain click: the configured `default_adapter`
    /// when it is installed, otherwise the first installed agent.
    pub fn agent_launcher_default(&self) -> Option<AgentLauncherEntry> {
        let entries = self.agent_launcher_entries();
        let configured = self.config.agent_ui.launcher.default_adapter.as_deref();
        if let Some(id) = configured.map(str::trim).filter(|id| !id.is_empty()) {
            if let Some(entry) = entries.iter().find(|entry| entry.adapter_id == id) {
                return Some(entry.clone());
            }
        }
        entries.first().cloned()
    }

    /// Domain name of the active pane, if it can be resolved.
    pub(crate) fn active_pane_domain_name(&self) -> Option<String> {
        let pane = self.get_active_pane_or_overlay()?;
        Mux::get()
            .get_domain(pane.domain_id())
            .map(|domain| domain.domain_name().to_string())
    }

    /// The directory of the agent session running in the active pane, when
    /// that pane is in a WSL distro and cannot report its own directory.
    ///
    /// A distro pane's directory comes from OSC 7 or, failing that, from the
    /// Windows process hosting it — `wsl.exe`, which always sits in the Windows
    /// home. A shell can be taught to send OSC 7; an agent pane started or
    /// resumed by the launcher never ran a shell prompt, so it has nothing but
    /// that guess. Its session file, though, records where it runs (the herd
    /// reads it), in the distro's own Linux form.
    pub(crate) fn wsl_active_pane_session_cwd(&self) -> Option<PathBuf> {
        let pane = self.get_active_pane_or_overlay()?;
        self.wsl_pane_session_cwd(&pane)
    }

    /// [`Self::wsl_active_pane_session_cwd`] for any pane: the Worktree picker
    /// acts on its target pane, which need not be the active one, and would
    /// otherwise open in the `wsl.exe` host's Windows home.
    pub(crate) fn wsl_pane_session_cwd(&self, pane: &Arc<dyn Pane>) -> Option<PathBuf> {
        let domain = Mux::get()
            .get_domain(pane.domain_id())?
            .domain_name()
            .to_string();
        wsl_paths::distro_for_domain(&domain, &self.config)?;
        let raw = crate::termwindow::composer::pane_cwd(pane);
        if raw
            .as_deref()
            .is_some_and(|raw| !wsl_paths::is_windows_drive_path(raw))
        {
            // A Linux directory from OSC 7: the pane knows where it is.
            return None;
        }
        let herd = self.agent_herd_state.try_borrow().ok()?;
        herd.agents
            .iter()
            .find(|agent| agent.pane_id == Some(pane.pane_id()) && agent.origin.distro().is_some())?
            .cwd
            .clone()
    }

    /// The directory a new tab or split taken from the active pane should
    /// inherit, when the mux would otherwise inherit the wrong one.
    ///
    /// Only for a WSL pane spawning into its own domain without a directory
    /// of its own: the mux would hand on the `wsl.exe` host's Windows home
    /// (see [`Self::wsl_active_pane_session_cwd`]). The agent session's
    /// directory wins; with none, `~`, where a new tab of that distro starts.
    /// `None` leaves the mux's own inheritance alone.
    pub(crate) fn wsl_inherited_cwd(&self, target: &SpawnTabDomain) -> Option<PathBuf> {
        let source = self.active_pane_domain_name()?;
        let same_domain = match target {
            SpawnTabDomain::CurrentPaneDomain => true,
            SpawnTabDomain::DomainName(name) => *name == source,
            _ => false,
        };
        if !same_domain {
            return None;
        }
        wsl_paths::distro_for_domain(&source, &self.config)?;
        if let Some(cwd) = self.wsl_active_pane_session_cwd() {
            return Some(cwd);
        }
        let raw = crate::termwindow::composer::active_pane_cwd(self);
        match raw {
            Some(raw) if !wsl_paths::is_windows_drive_path(&raw) => None,
            _ => Some(PathBuf::from(wsl_paths::WSL_HOME_CWD)),
        }
    }

    fn domain_is_registered(&self, name: &str) -> bool {
        Mux::get().get_domain_by_name(name).is_some()
    }

    /// First registered WSL domain, used by `launcher.prefer_wsl`.
    ///
    /// `WslDistro::is_default` is parsed by the config crate but dropped by
    /// `WslDomain::default_domains()`, so "the default distro" is not
    /// available here without editing an upstream struct. Registration order
    /// follows `wsl.exe -l -v` output; pin a specific distro with
    /// `agent_ui.launcher.domain` if that order is not what you want.
    fn first_wsl_domain_name(&self) -> Option<String> {
        Mux::get()
            .iter_domains()
            .iter()
            .filter(|domain| domain.spawnable())
            .map(|domain| domain.domain_name().to_string())
            .find(|name| wsl_paths::is_wsl_domain(name, &self.config))
    }

    /// Domain a launched agent should spawn into.
    ///
    /// Precedence: the adapter's own `launch_domain`, then
    /// `agent_ui.launcher.domain`, then `prefer_wsl`, then the active pane's
    /// domain. A configured name that is not registered warns and falls
    /// through rather than failing the spawn — `resolve_spawn_tab_domain`
    /// returns an error for unknown names, which would surface as a silent
    /// no-op on click.
    /// True when the launch must be pulled back to this machine: the user asked
    /// for `ForceLocal` and the active pane is a session somewhere else.
    ///
    /// The agent CLI and its credentials live on the workstation, so following
    /// an SSH pane onto the remote host almost always fails or starts an
    /// unrelated install. Probing costs a foreground-process fetch, so this is
    /// evaluated once per launch and threaded into the domain and cwd choices
    /// rather than being re-asked by each.
    fn agent_launch_forced_local(&self) -> bool {
        if self.config.agent_ui.launcher.remote_behavior != AgentRemoteBehavior::ForceLocal {
            return false;
        }
        // Only probe the pane once the policy says the answer could matter;
        // `pane_looks_remote` costs a foreground-process fetch.
        let pane_looks_remote = self
            .get_active_pane_or_overlay()
            .is_some_and(|pane| self.pane_looks_remote(&pane));
        agent_launch_forced_local(
            self.config.agent_ui.launcher.remote_behavior,
            pane_looks_remote,
        )
    }

    fn agent_launch_domain(
        &self,
        entry: &AgentLauncherEntry,
        forced_local: bool,
    ) -> SpawnTabDomain {
        let launcher = &self.config.agent_ui.launcher;
        for configured in [entry.launch_domain.as_deref(), launcher.domain.as_deref()]
            .into_iter()
            .flatten()
        {
            let name = configured.trim();
            if name.is_empty() {
                continue;
            }
            if self.domain_is_registered(name) {
                return SpawnTabDomain::DomainName(name.to_string());
            }
            log::warn!(
                "agent launcher: domain {:?} is not registered; \
                 falling back to the active pane's domain",
                name
            );
        }

        if launcher.prefer_wsl {
            // Already inside a distro: stay there rather than hopping to
            // whichever distro happens to be registered first.
            let already_wsl = self
                .active_pane_domain_name()
                .map(|name| wsl_paths::is_wsl_domain(&name, &self.config))
                .unwrap_or(false);
            if !already_wsl {
                if let Some(name) = self.first_wsl_domain_name() {
                    return SpawnTabDomain::DomainName(name);
                }
            }
        }

        // Checked last so an explicitly configured domain, and the WSL
        // preference on Windows, still win — both already name a local target.
        if forced_local {
            return SpawnTabDomain::DomainName("local".to_string());
        }

        SpawnTabDomain::CurrentPaneDomain
    }

    /// Rewrite `cwd` so it means the same directory inside `target`.
    ///
    /// `None` drops the cwd from the spawn, letting the target domain use its
    /// own default — the right answer whenever the path cannot be expressed in
    /// the target's filesystem.
    pub fn translate_cwd_for_domain(
        &self,
        cwd: PathBuf,
        target: &SpawnTabDomain,
    ) -> Option<PathBuf> {
        let source = self.active_pane_domain_name();
        let target_name = match target {
            SpawnTabDomain::DomainName(name) => Some(name.clone()),
            // CurrentPaneDomain and the id/default forms all resolve to
            // something we cannot name cheaply; treat them as "same domain".
            _ => source.clone(),
        };
        let (Some(source), Some(target_name)) = (source, target_name) else {
            return Some(cwd);
        };
        if source == target_name {
            return Some(cwd);
        }

        let source_distro = wsl_paths::distro_for_domain(&source, &self.config);
        let target_distro = wsl_paths::distro_for_domain(&target_name, &self.config);
        match (source_distro, target_distro) {
            // Host -> WSL needs no work: fixup_command hands the path to
            // `wsl.exe --cd`, which accepts Windows paths and translates them.
            (None, Some(_)) => Some(cwd),
            (Some(distro), None) => wsl_paths::wsl_to_windows(&cwd.to_string_lossy(), &distro),
            (Some(source_distro), Some(target_distro)) if source_distro == target_distro => {
                Some(cwd)
            }
            // Distro A's paths generally do not exist in distro B.
            (Some(_), Some(_)) => None,
            // Two different non-WSL domains, e.g. local -> SSH. A local path
            // is meaningless on the remote, so don't send one.
            (None, None) => None,
        }
    }

    /// Apply the project-root walk, staying in the right filesystem view.
    pub(crate) fn project_root_for(&self, cwd: &str, source_distro: Option<&str>) -> PathBuf {
        let markers = &self.config.agent_ui.launcher.project_markers;
        match source_distro {
            // The pane lives inside a distro, so the marker walk has to stat
            // the distro's filesystem. From the Windows side that is only
            // reachable through the UNC share, so walk there and map back.
            Some(distro) => wsl_paths::wsl_to_windows(cwd, distro)
                .and_then(|probe| nearest_project_root(&probe, markers))
                .and_then(|root| wsl_paths::windows_to_wsl(&root.to_string_lossy(), distro))
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from(cwd)),
            None => {
                let cwd = PathBuf::from(cwd);
                nearest_project_root(&cwd, markers).unwrap_or(cwd)
            }
        }
    }

    /// Directory a launched agent should start in, honoring the sticky
    /// project-root toggle and the target domain. `None` means "let the domain
    /// decide".
    ///
    /// A launch into a WSL distro starts in the Linux home (`~`, like a new tab
    /// there) when the source pane's directory says nothing about where the
    /// user is — see [`wsl_paths::wsl_launch_home`]. `None` would not do that:
    /// a spawn with an explicit command applies the global `default_cwd`, not
    /// the WSL domain's `~`, so `wsl.exe` would start in the Windows profile.
    fn agent_launch_cwd(
        &self,
        target: &SpawnTabDomain,
        forced_local: bool,
        argv: &[String],
    ) -> Option<PathBuf> {
        let target_is_wsl = spawn_domain_distro(target, &self.config).is_some()
            || wsl_paths::wsl_exec_distro(argv).is_some();
        if forced_local {
            // The active pane's directory names a path on the remote host and
            // means nothing here, so borrow the newest local pane's directory
            // instead. With no local pane to borrow from, fall back to the home
            // directory rather than letting the domain inherit a remote path.
            let raw = self
                .newest_local_pane_cwd()
                .unwrap_or_else(|| config::HOME_DIR.clone())
                .to_string_lossy()
                .into_owned();
            if target_is_wsl {
                if let Some(home) = wsl_paths::wsl_launch_home(Some(&raw), false, &config::HOME_DIR)
                {
                    return Some(home);
                }
            }
            let cwd = if self.agent_launcher_project_root {
                self.project_root_for(&raw, None)
            } else {
                PathBuf::from(raw)
            };
            return Some(cwd);
        }

        // An agent pane in a distro knows its directory only from its session.
        let raw = self
            .wsl_active_pane_session_cwd()
            .map(|cwd| cwd.to_string_lossy().into_owned())
            .or_else(|| crate::termwindow::composer::active_pane_cwd(self));
        let source_distro = self
            .active_pane_domain_name()
            .and_then(|name| wsl_paths::distro_for_domain(&name, &self.config));
        if target_is_wsl {
            if let Some(home) = wsl_paths::wsl_launch_home(
                raw.as_deref(),
                source_distro.is_some(),
                &config::HOME_DIR,
            ) {
                return Some(home);
            }
        }
        let raw = raw?;

        let cwd = if self.agent_launcher_project_root {
            // Falls back to the pane directory when the pane is not inside a
            // project; refusing to launch would be worse than launching here.
            self.project_root_for(&raw, source_distro.as_deref())
        } else {
            PathBuf::from(raw)
        };

        self.translate_cwd_for_domain(cwd, target)
    }

    /// Start a fresh agent session, placed per `agent_ui.launcher` config
    /// (a new tab, a split, or a split that gets zoomed), the Alt-click
    /// inversion, and — for the second and later agent in a tab — the tile
    /// policy that spreads repeat launches across an even-ish grid instead
    /// of nondeterministically halving whatever pane a previous launch made
    /// active.
    ///
    /// `override_target` is the explicit target chosen from the launcher's
    /// submenu (Split pane / Fullscreen / New tab); it wins over both the
    /// configured `open_in` and the Alt-click inversion. Pass `None` for the
    /// plain-click/Alt-click path.
    ///
    /// The argv comes only from config (built-in defaults or user Lua), never
    /// from pane text, and the action is always user-initiated — so unlike
    /// Resume/Attach this is deliberately not gated by
    /// `agent_ui.enable_control_actions`.
    pub fn launch_agent(
        &mut self,
        entry: &AgentLauncherEntry,
        override_target: Option<AgentLaunchTarget>,
        invert_target: bool,
    ) {
        if entry.argv.is_empty() {
            return;
        }
        let forced_local = self.agent_launch_forced_local();
        // Passing cwd explicitly is required: `Mux::resolve_cwd` would
        // otherwise inherit the pane directory, ignore project-root mode, and
        // drop the cwd entirely whenever the target domain differs.
        let domain = self.agent_launch_domain(entry, forced_local);
        let cwd = self.agent_launch_cwd(&domain, forced_local, &entry.argv);
        let mut argv = entry.argv.clone();
        let cwd = wsl_exec_start_dir(&mut argv, cwd);
        #[cfg(tgz_tower)]
        if let Some(why) =
            crate::termwindow::tgz_tower::launch_refusal(&entry.adapter_id, cwd.as_deref())
        {
            crate::termwindow::tgz_notify::status(wezterm_toast_notification::ToastNotification {
                title: "Agent not started".to_string(),
                message: why,
                url: None,
                timeout: Some(std::time::Duration::from_secs(8)),
            });
            return;
        }
        let placement = self.agent_launch_placement(invert_target, override_target);
        // A configured per-adapter title wins over the derived
        // "Claude agent"-style label; both become the pane's spawn title,
        // which is what names a tab whose foreground process is the wslhost
        // shim (any WSL-hosted agent on Windows).
        let adapter = self.agent_adapter_config_by_id(Some(&entry.adapter_id));
        let label = adapter
            .as_ref()
            .and_then(|adapter| adapter.tab_title.clone())
            .unwrap_or_else(|| format!("{} agent", entry.label));
        self.spawn_agent(
            SpawnCommand {
                label: Some(label),
                args: Some(argv),
                cwd,
                domain,
                ..Default::default()
            },
            placement,
        );
    }

    /// The active pane of tab `tab_idx`, with its domain name.
    fn tab_active_pane_and_domain(&self, tab_idx: usize) -> Option<(Arc<dyn Pane>, String)> {
        let mux = Mux::get();
        let tab = mux
            .get_window(self.mux_window_id)?
            .get_tab_at_idx(tab_idx)
            .cloned()?;
        let pane = tab.get_active_pane()?;
        let domain = mux.get_domain(pane.domain_id())?.domain_name().to_string();
        Some((pane, domain))
    }

    /// The linked git worktree tab `tab_idx`'s active pane is in, when the
    /// worktree feature is on and the pane runs a shell that can remove it.
    /// Never blocks paint: a network path is probed off-thread.
    pub(crate) fn tab_worktree_top(&self, tab_idx: usize) -> Option<PathBuf> {
        if !self.config.agent_ui.launcher.worktree.enabled {
            return None;
        }
        let (pane, domain) = self.tab_active_pane_and_domain(tab_idx)?;
        if cfg!(windows) && domain == "local" {
            return None;
        }
        let cwd = pane_working_dir(&pane)?;
        vcs::probe_path_off_thread(
            &vcs::WORKTREE_TOP_PROBES,
            &cwd,
            crate::termwindow::tgz_worktree::linked_worktree_top,
        )
    }

    /// Remove the linked worktree tab `tab_idx` is in: `git worktree remove`
    /// (which refuses uncommitted changes) runs in a new tab of the same
    /// domain, and the old tab closes. Refused while the tab still runs
    /// something, so an agent never loses its folder under it.
    pub(crate) fn remove_tab_worktree(&mut self, tab_idx: usize) {
        let Some(top) = self.tab_worktree_top(tab_idx) else {
            return;
        };
        let mux = Mux::get();
        let Some((tab, is_last_tab)) = mux.get_window(self.mux_window_id).and_then(|window| {
            let tab = window.get_tab_at_idx(tab_idx).cloned()?;
            Some((tab, window.count_tabs() <= 1))
        }) else {
            return;
        };
        if !tab.can_close_without_prompting(mux::pane::CloseReason::Tab) {
            crate::termwindow::tgz_notify::status(wezterm_toast_notification::ToastNotification {
                title: "Worktree".to_string(),
                message: "Quit what is running in this tab first, then remove its worktree."
                    .to_string(),
                url: None,
                timeout: Some(Duration::from_secs(5)),
            });
            return;
        }
        let Some((_, domain_name)) = self.tab_active_pane_and_domain(tab_idx) else {
            return;
        };
        let domain = SpawnTabDomain::DomainName(domain_name);
        let cwd = self.translate_cwd_for_domain(top, &domain);
        log::info!("worktree remove: domain {domain:?}, cwd {cwd:?}");
        self.spawn_agent(
            SpawnCommand {
                label: Some("Remove worktree".to_string()),
                args: Some(crate::termwindow::tgz_worktree::remove_argv()),
                cwd,
                domain,
                ..Default::default()
            },
            agent_launch::AgentPlacement::NewTab,
        );
        // The last tab stays: closing it would take the window with it.
        if !is_last_tab {
            mux.remove_tab(tab.tab_id());
        }
    }

    /// [`Self::launch_agent_in_worktree`] for the adapter with this id.
    pub fn launch_agent_in_worktree_by_id(&mut self, adapter_id: &str) {
        let entry = self
            .agent_launcher_entries()
            .iter()
            .find(|entry| entry.adapter_id == adapter_id)
            .cloned();
        if let Some(entry) = entry {
            self.launch_agent_in_worktree(&entry);
        }
    }

    /// Start a fresh agent in a new tab, on a new branch checked out in a new
    /// `git worktree` of the repository the launch would otherwise start in.
    ///
    /// The worktree is made by a script that runs first in the new pane (see
    /// `tgz_worktree`), so this blocks on nothing and works the same in a WSL
    /// distro or over SSH. Same trust model as [`Self::launch_agent`]: argv
    /// from config, a click to start it, and a branch name built here.
    pub fn launch_agent_in_worktree(&mut self, entry: &AgentLauncherEntry) {
        let settings = &self.config.agent_ui.launcher.worktree;
        if !settings.enabled || entry.argv.is_empty() {
            return;
        }
        let forced_local = self.agent_launch_forced_local();
        let domain = self.agent_launch_domain(entry, forced_local);
        let cwd = self.agent_launch_cwd(&domain, forced_local, &entry.argv);
        let branch = crate::termwindow::tgz_worktree::branch_name(
            &settings.branch_prefix,
            &entry.adapter_id,
            &crate::termwindow::tgz_worktree::branch_stamp_now(),
        );
        // On Windows only the local domain runs a Windows shell; WSL and SSH
        // domains have `sh`. A `wsl.exe` launch is recognised from its argv.
        let target_is_posix = !cfg!(windows) || !self.spawn_domain_is_local(&domain);
        let Some(mut argv) = crate::termwindow::tgz_worktree::launch_argv(
            &entry.argv,
            &branch,
            settings.root.as_deref(),
            target_is_posix,
        ) else {
            crate::termwindow::tgz_notify::status(wezterm_toast_notification::ToastNotification {
                title: "Worktree".to_string(),
                message: "A new worktree needs a POSIX shell: launch the agent in WSL, \
                          or on macOS or Linux."
                    .to_string(),
                url: None,
                timeout: Some(Duration::from_secs(6)),
            });
            return;
        };
        let cwd = wsl_exec_start_dir(&mut argv, cwd);
        let adapter = self.agent_adapter_config_by_id(Some(&entry.adapter_id));
        let label = adapter
            .as_ref()
            .and_then(|adapter| adapter.tab_title.clone())
            .unwrap_or_else(|| format!("{} agent", entry.label));
        log::info!(
            "worktree launch {}: branch {branch}, domain {domain:?}, cwd {cwd:?}",
            entry.adapter_id
        );
        self.spawn_agent(
            SpawnCommand {
                label: Some(format!("{label} \u{b7} {branch}")),
                args: Some(argv),
                cwd,
                domain,
                ..Default::default()
            },
            agent_launch::AgentPlacement::NewTab,
        );
    }

    /// Whether `domain` spawns on this machine's own shell, the `local`
    /// domain, rather than in a WSL distro or on a remote host.
    fn spawn_domain_is_local(&self, domain: &SpawnTabDomain) -> bool {
        let mux = Mux::get();
        let name = match domain {
            SpawnTabDomain::DomainName(name) => Some(name.clone()),
            SpawnTabDomain::DomainId(id) => mux
                .get_domain(*id)
                .map(|domain| domain.domain_name().to_string()),
            SpawnTabDomain::CurrentPaneDomain => self.active_pane_domain_name(),
            SpawnTabDomain::DefaultDomain => Some(mux.default_domain().domain_name().to_string()),
        };
        name.map_or(true, |name| name == "local")
    }

    /// Resolve `agent_ui.launcher.open_in` (plus the Alt-click inversion or
    /// an explicit submenu override) into a concrete `AgentPlacement`,
    /// using the active tab's current panes for tiling geometry.
    fn agent_launch_placement(
        &self,
        invert_target: bool,
        override_target: Option<AgentLaunchTarget>,
    ) -> agent_launch::AgentPlacement {
        let launcher = &self.config.agent_ui.launcher;
        let target =
            agent_launch::resolve_launch_target(launcher.open_in, invert_target, override_target);

        let mux = Mux::get();
        let Some(tab) = mux.get_active_tab_for_window(self.mux_window_id) else {
            return agent_launch::AgentPlacement::NewTab;
        };
        let Some(active_pane) = tab.get_active_pane() else {
            return agent_launch::AgentPlacement::NewTab;
        };

        // A pane half narrower than this or shorter than this is not worth
        // tiling into; the launch falls back to a new tab instead.
        const MIN_TILE_COLUMNS: usize = 40;
        const MIN_TILE_ROWS: usize = 12;
        let cell_width = self.render_metrics.cell_size.width as usize;
        let cell_height = self.render_metrics.cell_size.height as usize;

        let eligible_panes: Vec<agent_launch::PaneGeom> = tab
            .iter_panes_ignoring_zoom()
            .into_iter()
            // Neither utility pane is a place to put an agent: the worktree
            // picker is already a narrow column, and splitting the insight pane
            // would hide half of the very list you launched from.
            .filter(|pos| !is_worktree_pane(&pos.pane))
            .map(|pos| agent_launch::PaneGeom {
                pane_id: pos.pane.pane_id(),
                index: pos.index,
                pixel_width: pos.pixel_width,
                pixel_height: pos.pixel_height,
            })
            .collect();

        agent_launch::agent_placement(
            target,
            launcher.tile,
            match launcher.split_direction {
                AgentSplitDirection::Horizontal => SplitDirection::Horizontal,
                AgentSplitDirection::Vertical => SplitDirection::Vertical,
            },
            launcher.split_size_percent,
            launcher.max_panes_per_tab,
            active_pane.pane_id(),
            &eligible_panes,
            cell_width * MIN_TILE_COLUMNS,
            cell_height * MIN_TILE_ROWS,
        )
    }

    /// How long a session scan stays fresh: only long enough to absorb a
    /// double-click.
    ///
    /// Every menu open rescans. The list it replaces stays on screen until the
    /// rescan lands, and a rescan is a `stat` sweep plus reads of what changed
    /// (see `sessions::DETAILS_CACHE`). A longer TTL served the previous list
    /// to an open made right after an agent exited.
    const SESSION_SCAN_TTL: Duration = Duration::from_secs(2);

    /// A session scan that has not reported back after this long is presumed
    /// dead and no longer blocks the next one (see `herd_scan_is_due`).
    ///
    /// Generous, because a first scan over a WSL share may boot the distro and
    /// then read hundreds of transcript heads.
    const SESSION_SCAN_WATCHDOG: Duration = Duration::from_secs(60);

    /// A session scan is running and has not outlived the watchdog.
    fn agent_session_scan_in_flight(&self) -> bool {
        self.agent_session_scan_started_at
            .is_some_and(|started_at| started_at.elapsed() < Self::SESSION_SCAN_WATCHDOG)
    }

    /// Start a background scan for resumable sessions unless one is already in
    /// flight or the cached answer is still fresh.
    ///
    /// Statting every transcript and head-reading the newest few is filesystem
    /// work, so it happens on a worker thread and is applied back on the GUI
    /// thread. Called from the click that opens the submenu, never from paint.
    pub fn kick_agent_session_scan(&mut self) {
        // The machine-wide herd cache feeds both the live set a restore's
        // plan is checked against and the snapshot recording gate, and the
        // paint path only kicks it when the herd *section* is enabled. Kick
        // it here too, so opening either dropdown is enough to get it going.
        self.kick_agent_herd_scan();
        if !herd_scan_is_due(
            self.agent_session_scan_started_at,
            self.agent_session_cache
                .as_ref()
                .map(|scan| scan.scanned_at),
            Self::SESSION_SCAN_TTL,
            Self::SESSION_SCAN_WATCHDOG,
            Instant::now(),
        ) {
            return;
        }
        if let Some(stuck) = self.agent_session_scan_started_at {
            log::warn!(
                "agent session scan started {:?} ago never reported back; starting another",
                stuck.elapsed()
            );
        }
        let limit = self.agent_resume_menu_limit();
        if limit == 0 {
            return;
        }
        let Some(home) = dirs_next::home_dir() else {
            return;
        };
        let Some(window) = self.window.clone() else {
            return;
        };
        // Read config here; the worker has no handle on it.
        let distros = self.wsl_session_distro_specs();
        let newer_than = self.agent_resume_menu_cutoff();
        // Only a menu with nothing to show yet gets the quick first page; a
        // stale list already on screen is better than one cut down to a page.
        let first_page = self.agent_session_cache.is_none() && limit > SESSION_SCAN_FIRST_PAGE;

        let started = Instant::now();
        self.agent_session_scan_started_at = Some(started);
        let future = promise::spawn::spawn_into_new_thread(move || {
            // Same roots the herd scan uses: on Windows the transcripts are
            // inside the distro, not under the Windows home.
            // Roots, not bare homes: each session keeps the origin it was
            // found under, so a WSL session resumes inside its distro.
            let roots = agent_session_roots(home, &distros);
            // The scan thread must not touch the mux or any GUI state, so each
            // result is applied back on the GUI thread, which then repaints:
            // paint is on demand, and an open menu would otherwise sit on
            // `Scanning…` until the pointer moved.
            let apply = |sessions: Vec<crate::agent_herd::sessions::AgentSession>, done: bool| {
                window.notify(TermWindowNotif::Apply(Box::new(move |term_window| {
                    // Clear only our own marker: after the watchdog, a newer
                    // scan owns it.
                    if done && term_window.agent_session_scan_started_at == Some(started) {
                        term_window.agent_session_scan_started_at = None;
                    }
                    let current = term_window
                        .agent_session_cache
                        .as_ref()
                        .map(|scan| scan.started_at);
                    if !session_scan_supersedes(current, started) {
                        return;
                    }
                    term_window.agent_session_cache = Some(crate::termwindow::AgentSessionScan {
                        started_at: started,
                        scanned_at: Instant::now(),
                        sessions: Arc::new(sessions),
                    });
                    if let Some(window) = term_window.window.as_ref() {
                        window.invalidate();
                    }
                })));
            };
            // Before the reads, which may be slow: a distro seen now is kept
            // even if this scan never finishes.
            wsl_paths::persist_session_distros();
            if first_page {
                // A month of transcripts is hundreds of head reads, and over a
                // WSL share that is seconds. Show the newest page first; the
                // full pass below re-reads none of it (the details cache).
                apply(
                    crate::agent_herd::sessions::collect_recent_sessions_in(
                        &roots,
                        SESSION_SCAN_FIRST_PAGE,
                        newer_than,
                    ),
                    false,
                );
            }
            let (sessions, stats) =
                crate::agent_herd::sessions::scan_recent_sessions_in(&roots, limit, newer_than);
            // One line per menu open, at info so it reaches the log file: a
            // session missing from the menu is otherwise indistinguishable
            // from one in a home that was never scanned.
            log::info!(
                "agent session scan: {} listed of {} candidates in {:?} \
                 (headless {}, no cwd {}, wrong dir {}, unreadable {}, bad id {}, duplicate {}; \
                 {} reads) from {}",
                stats.listed,
                stats.candidates,
                started.elapsed(),
                stats.headless,
                stats.no_cwd,
                stats.wrong_dir,
                stats.unreadable,
                stats.bad_id,
                stats.duplicates,
                stats.reads,
                roots
                    .iter()
                    .map(|root| root.home.display().to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            apply(sessions, true);
            Ok::<(), anyhow::Error>(())
        });
        promise::spawn::spawn(async move {
            if let Err(err) = future.await {
                log::error!("agent session scan failed: {err:#}");
            }
        })
        .detach();
    }

    /// Resume the session a menu row was painted for.
    ///
    /// Resolved by `(adapter_id, session_id)` in the *current* scan, with
    /// `index` as the fast path: a rescan may have landed between paint and
    /// click and shifted every row, and resuming whatever now sits at `index`
    /// would continue a session the user did not pick.
    ///
    /// The session's own directory is used rather than the active pane's, and
    /// the project-root toggle deliberately does not apply: a resumed session
    /// has to come back up where it left off or its relative paths break.
    ///
    /// Like `launch_agent` and unlike the toolbelt's Resume button, this is not
    /// gated by `agent_ui.enable_control_actions`. That gate exists because the
    /// toolbelt takes its session id from pane text, which an agent's own output
    /// can forge. Here the argv comes from config, the id comes from a
    /// filesystem enumeration under the user's own agent state directories and
    /// is charset-checked before it can reach argv, and the user picked the row.
    pub fn resume_agent_session(
        &mut self,
        index: usize,
        adapter_id: &str,
        session_id: &str,
        target: Option<AgentLaunchTarget>,
    ) {
        let is_row = |session: &&crate::agent_herd::sessions::AgentSession| {
            session.adapter_id == adapter_id && session.session_id == session_id
        };
        let Some(session) = self
            .agent_session_cache
            .as_ref()
            .and_then(|scan| {
                scan.sessions
                    .get(index)
                    .filter(is_row)
                    .or_else(|| scan.sessions.iter().find(is_row))
            })
            .cloned()
        else {
            // The session left the scan between paint and click; nothing to do.
            return;
        };
        self.resume_agent_session_by_id(
            &session.adapter_id,
            &session.session_id,
            session.cwd.clone(),
            Some(&session.label),
            &session.origin,
            target,
        );
    }

    /// Resume a session identified directly rather than by cache position.
    ///
    /// The herd section knows an agent's adapter, session id and cwd but has no
    /// index into `agent_session_cache`, and a detached herd row (no pane to
    /// signal) can only be brought back this way.
    pub fn resume_agent_session_by_id(
        &mut self,
        adapter_id: &str,
        session_id: &str,
        session_cwd: PathBuf,
        session_title: Option<&str>,
        origin: &SessionOrigin,
        target: Option<AgentLaunchTarget>,
    ) {
        let Some(spawn) = self.agent_resume_spawn_command(
            adapter_id,
            session_id,
            session_cwd,
            session_title,
            origin,
            false,
        ) else {
            return;
        };
        // A plain resume click falls back to `resume_open_in` (default
        // `NewTab`: the session gets the whole tab) rather than the fresh-launch
        // `open_in`, which splits. An explicit target override still wins.
        let override_target = target.or(Some(self.config.agent_ui.launcher.resume_open_in));
        let placement = self.agent_launch_placement(false, override_target);
        self.spawn_agent(spawn, placement);
    }

    /// How many sessions one restore click may reopen.
    fn agent_restore_limit(&self) -> usize {
        self.config
            .agent_ui
            .launcher
            .restore_last_window_sessions
            .min(MAX_RESTORE_LAST_WINDOW_SESSIONS) as usize
    }

    /// The restore offer, or `None` when there is nothing to reopen.
    pub(crate) fn agent_restore_candidates(&self) -> Option<Arc<tgz_last_session::LastWindowSet>> {
        if self.agent_restore_limit() == 0 {
            return None;
        }
        self.last_window_sessions.clone()
    }

    /// Reopen the agent sessions that were running in the last window of the
    /// previous run, one per new tab.
    ///
    /// Placement is not consulted: the user asked for tabs, and recomputing
    /// `agent_launch_placement` per session would be wrong anyway — each call
    /// would see the pre-restore layout, because the earlier spawns are still in
    /// flight.
    pub fn restore_last_window_agent_sessions(&mut self) {
        // Cloned, not taken: the row is cleared at the end, and only if the
        // restore actually spawned something. Taking it up front meant a restore
        // that reopened nothing -- every cwd deleted, the adapter disabled --
        // still burned the offer, leaving the user with a toast and no way back.
        let Some(entries) = self.last_window_sessions.clone() else {
            return;
        };

        // Machine-wide and liveness-filtered, so this also catches a session
        // running in another window or another TGZTerminal process.
        let live: HashSet<(String, String)> = self
            .agent_herd_session_cache
            .as_ref()
            .map(|(_, sessions)| {
                sessions
                    .iter()
                    .map(|s| (s.vendor.adapter_id().to_string(), s.session_id.clone()))
                    .collect()
            })
            .unwrap_or_default();

        // `agent_adapter_config_by_id` deliberately does not check `enabled`, so
        // the batch has to.
        let enabled: HashSet<String> = self
            .merged_agent_adapters()
            .iter()
            .filter(|(_, adapter)| adapter.enabled)
            .map(|(id, _)| id.clone())
            .collect();

        // Shells are reopened beside the agents, outside the agent plan: they
        // have no session to check and no cap of their own here.
        let (shell_entries, agent_entries): (Vec<SnapshotSession>, Vec<SnapshotSession>) =
            entries.sessions.iter().cloned().partition(|s| s.is_shell());

        // A restore that reopens nothing shows one toast and no reason; say per
        // entry why it was dropped, for whoever has to find out.
        for entry in &agent_entries {
            let key = (entry.adapter_id.clone(), entry.session_id.clone());
            if live.contains(&key) {
                log::info!(
                    "restore: skipping {} {}: still running",
                    entry.adapter_id,
                    entry.session_id
                );
            } else if !enabled.contains(&entry.adapter_id) {
                log::info!(
                    "restore: skipping {} {}: adapter not enabled",
                    entry.adapter_id,
                    entry.session_id
                );
            }
        }
        let plan =
            plan_session_restore(&agent_entries, &live, &enabled, self.agent_restore_limit());
        let mut skips = plan.skips;
        let mut spawns: HashMap<(String, String), SpawnCommand> =
            HashMap::with_capacity(plan.spawn.len());
        for entry in plan.spawn {
            match self.agent_resume_spawn_command(
                &entry.adapter_id,
                &entry.session_id,
                entry.cwd.clone(),
                entry.label.as_deref(),
                &entry.origin(),
                true,
            ) {
                Some(spawn) => {
                    // A directory that is gone — from this side *or* from the
                    // session's own filesystem — cannot host a resumed agent.
                    // A WSL session records a Linux cwd, which the Windows
                    // process can only see through the distro's UNC share;
                    // without the second view every WSL session was skipped
                    // here and a restore click could never restore anything.
                    //
                    // The spawn domain names the distro only for a registered
                    // WSL domain. A resume through `wsl.exe` runs on the local
                    // domain, so the session's own distro has to answer there,
                    // or every such session was counted as "folder gone".
                    let distro = spawn_domain_distro(&spawn.domain, &self.config)
                        .or_else(|| entry.distro.clone());
                    let windows_view = distro.as_deref().and_then(|distro| {
                        wsl_paths::wsl_to_windows(&entry.cwd.to_string_lossy(), distro)
                    });
                    if !entry.cwd.is_dir() && !windows_view.is_some_and(|path| path.is_dir()) {
                        log::info!(
                            "restore: skipping {} {}: cwd {} not found (distro {distro:?})",
                            entry.adapter_id,
                            entry.session_id,
                            entry.cwd.display()
                        );
                        skips.missing_dir += 1;
                        continue;
                    }
                    log::info!(
                        "restore: reopening {} {} in {:?}",
                        entry.adapter_id,
                        entry.session_id,
                        spawn.domain
                    );
                    spawns.insert((entry.adapter_id.clone(), entry.session_id.clone()), spawn);
                }
                None => {
                    log::info!(
                        "restore: skipping {} {}: no resume command resolved",
                        entry.adapter_id,
                        entry.session_id
                    );
                    skips.no_resume += 1;
                }
            }
        }

        let mut shells = 0usize;
        if self.config.agent_ui.launcher.restore_shells {
            for entry in shell_entries {
                match self.shell_restore_spawn(&entry) {
                    Some(spawn) => {
                        spawns.insert((entry.adapter_id.clone(), entry.session_id.clone()), spawn);
                        shells += 1;
                    }
                    None => skips.missing_dir += 1,
                }
            }
        }

        // Put each spawn back where its session sat: dropped sessions leave
        // their tab's split tree, which collapses around them. A tab of shells
        // alone stays shut when none of its agents came back.
        let tabs: Vec<_> = restore_tab_plans(&entries.tabs, spawns)
            .into_iter()
            .filter(|tab| tab.leaves().iter().any(|spawn| spawn.args.is_some()))
            .collect();
        let shells = shells.min(
            tabs.iter()
                .flat_map(|tab| tab.leaves())
                .filter(|spawn| spawn.args.is_none())
                .count(),
        );

        // Only now is the offer spent. A double-click cannot restore twice
        // because the second click finds the row gone; a restore that produced
        // nothing leaves it in place.
        if !tabs.is_empty() {
            self.last_window_sessions = None;
        }
        self.spawn_agent_layouts(tabs, skips, shells);
    }

    /// The spawn that reopens a recorded shell pane: its domain's default
    /// program in its folder. `None` when the domain is gone or, for a folder
    /// this machine can see (local or WSL), the folder is.
    fn shell_restore_spawn(&self, entry: &SnapshotSession) -> Option<SpawnCommand> {
        let domain_name = entry.domain.clone()?;
        Mux::get().get_domain_by_name(&domain_name)?;
        let domain = SpawnTabDomain::DomainName(domain_name.clone());
        let visible_here = domain_name == "local" || entry.distro.is_some();
        if visible_here {
            let windows_view = entry
                .distro
                .as_deref()
                .and_then(|distro| wsl_paths::wsl_to_windows(&entry.cwd.to_string_lossy(), distro));
            if !entry.cwd.is_dir() && !windows_view.is_some_and(|path| path.is_dir()) {
                log::info!(
                    "restore: skipping a {domain_name} shell: cwd {} not found",
                    entry.cwd.display()
                );
                return None;
            }
        }
        let cwd = self.translate_cwd_for_domain(entry.cwd.clone(), &domain);
        Some(SpawnCommand {
            cwd,
            domain,
            ..Default::default()
        })
    }

    /// Build the spawn for a resume, or `None` when this session cannot be
    /// resumed.
    ///
    /// The one place a resume argv is constructed, so the id gate, the adapter
    /// lookup, the domain choice and the cwd translation cannot drift apart
    /// between the single-row click and a batch restore.
    ///
    /// `quiet` suppresses the per-session toast: a batch reports once at the end
    /// rather than once per skipped session.
    fn agent_resume_spawn_command(
        &self,
        adapter_id: &str,
        session_id: &str,
        session_cwd: PathBuf,
        session_title: Option<&str>,
        origin: &SessionOrigin,
        quiet: bool,
    ) -> Option<SpawnCommand> {
        // Ids reach argv as their own element. The transcript scan gates its own
        // ids, but the last-session snapshot is a file under `$HOME` like any
        // other, and this is the last place before argv that can still say no.
        if !crate::agent_herd::sessions::session_id_is_sane(session_id) {
            log::warn!("refusing to resume session id {session_id:?}: unsafe for argv");
            return None;
        }
        let adapter = self.agent_adapter_config_by_id(Some(adapter_id))?;
        let label = adapter_label(&adapter, adapter_id);
        let values = AgentActionTemplateValues {
            session_id: Some(session_id.to_string()),
            cwd: Some(session_cwd.clone()),
            home: dirs_next::home_dir(),
            attach_url: None,
        };
        let Some((mut argv, wsl_domain)) =
            self.resolve_agent_resume_anywhere(&adapter, &values, origin)
        else {
            if !quiet {
                crate::termwindow::tgz_notify::status(
                    wezterm_toast_notification::ToastNotification {
                        title: "Agent resume".to_string(),
                        message: format!("{label} has no resume command, or it is not on PATH"),
                        url: None,
                        timeout: Some(Duration::from_millis(2600)),
                    },
                );
            }
            return None;
        };

        let forced_local = self.agent_launch_forced_local();
        let domain = match (
            wsl_domain,
            self.agent_launcher_entries()
                .iter()
                .find(|entry| entry.adapter_id == adapter_id),
        ) {
            // Only that distro has the CLI; nowhere else can run it.
            (Some(domain), _) => domain,
            (None, Some(entry)) => self.agent_launch_domain(entry, forced_local),
            // The agent is resumable but not installed as a launcher entry;
            // fall back to the active pane's domain rather than refusing.
            (None, None) => SpawnTabDomain::CurrentPaneDomain,
        };
        let mut cwd = self.translate_cwd_for_domain(session_cwd, &domain);
        // The snapshot records the session's own view of the directory: a
        // Linux path for a session that ran inside a distro. When that spawn
        // goes back into a distro, `wsl.exe --cd` must be handed the Windows
        // form — it translates Windows paths itself, while a Linux path is
        // not a directory from this process and hangs `wsl.exe --cd`.
        if cwd
            .as_ref()
            .is_some_and(|path| path.to_string_lossy().starts_with('/'))
        {
            if let Some(distro) = spawn_domain_distro(&domain, &self.config) {
                let linux_path = cwd.as_ref().unwrap().to_string_lossy().to_string();
                if let Some(windows_form) = wsl_paths::wsl_to_windows(&linux_path, &distro) {
                    cwd = Some(windows_form);
                }
            }
        }
        // The `wsl.exe` fallback (no registered domain for the distro) gets the
        // directory as `--cd`; the local domain could not hand it over. The
        // session's own path is the right one there, before any translation
        // for the active pane's domain.
        if wsl_paths::wsl_exec_distro(&argv).is_some() {
            cwd = wsl_exec_start_dir(&mut argv, Some(values.cwd.clone().unwrap_or_default()));
        }
        // A wrong start directory is exactly what Claude answers with "This
        // conversation is from a different directory", so say where it went.
        log::info!(
            "resume {adapter_id} {session_id}: domain {domain:?}, cwd {cwd:?}, origin {origin:?}"
        );
        Some(SpawnCommand {
            label: Some(resume_tab_title(session_title, session_id, &label)),
            args: Some(argv),
            cwd,
            domain,
            ..Default::default()
        })
    }

    /// Launch the agent with the given adapter id, if it is still installed.
    pub fn launch_agent_by_id(
        &mut self,
        adapter_id: &str,
        target: Option<AgentLaunchTarget>,
        invert_target: bool,
    ) {
        let entry = self
            .agent_launcher_entries()
            .iter()
            .find(|entry| entry.adapter_id == adapter_id)
            .cloned();
        if let Some(entry) = entry {
            self.launch_agent(&entry, target, invert_target);
        }
    }

    /// Flip and persist the sticky project-root launch preference.
    pub fn toggle_agent_launcher_project_root(&mut self) {
        self.agent_launcher_project_root = !self.agent_launcher_project_root;
        crate::termwindow::tgz_ui_state::save_agent_launcher_project_root(
            self.agent_launcher_project_root,
        );
    }

    /// Whether the sidebar offers the toolbelt button: only when there is a
    /// toolbelt to hide, i.e. agent awareness and the strip are both on.
    pub(crate) fn sidebar_toolbelt_toggle_shown(&self) -> bool {
        self.config.agent_ui.enabled && self.config.agent_ui.show_pane_toolbelt
    }

    /// Whether the sidebar offers the Secure Keyboard Entry lock: wherever the
    /// platform has the feature (macOS).
    pub(crate) fn sidebar_secure_input_toggle_shown(&self) -> bool {
        crate::secure_input::SUPPORTED
    }

    /// The sidebar's toolbelt button: show or hide the agent pane toolbelt in
    /// this window, and remember it for windows opened later and restarts.
    pub fn toggle_pane_toolbelt_hidden(&mut self) {
        self.pane_toolbelt_hidden = !self.pane_toolbelt_hidden;
        crate::termwindow::tgz_ui_state::save_pane_toolbelt_hidden(self.pane_toolbelt_hidden);
        if self.pane_toolbelt_hidden {
            self.pane_toolbelt_painted.clear();
            self.pane_toolbelt_drag_start = None;
        }
        self.quad_generation += 1;
        if let Some(window) = self.window.as_ref() {
            window.invalidate();
        }
    }

    pub fn agent_launcher_project_root_enabled(&self) -> bool {
        self.agent_launcher_project_root
    }

    /// Adapters whose `process_names` match the pane's foreground process.
    ///
    /// Separated from the title path, which it previously shared: bundling both
    /// into one Option let a weak title hit on an earlier adapter mask a correct
    /// process match on a later one.
    fn process_agent_candidate(&self, process: Option<&str>) -> Vec<AgentIdentityCandidate> {
        let Some(process) = process.map(|process| basename(process).to_ascii_lowercase()) else {
            return Vec::new();
        };
        let mut candidates = Vec::new();
        for (id, adapter) in self.merged_agent_adapters().iter().cloned() {
            if !adapter.enabled {
                continue;
            }
            if adapter
                .process_names
                .iter()
                .any(|name| basename(name).eq_ignore_ascii_case(&process))
            {
                candidates.push(AgentIdentityCandidate {
                    kind: adapter_kind_from_id(&id, &adapter),
                    adapter_id: Some(id),
                    evidence: AgentEvidence::Process,
                    signals: 1,
                });
            }
        }
        candidates
    }

    fn agent_supported_actions(
        &self,
        adapter_id: Option<&str>,
        vars: &HashMap<String, String>,
        cwd: Option<&Path>,
        trusted_controls: bool,
    ) -> AgentActions {
        let mut actions = PassiveAgentAdapter.supported_actions(vars);
        actions.attach = false;
        let controls_allowed = agent_control_actions_allowed(
            self.config.agent_ui.enable_control_actions,
            trusted_controls,
            vars,
        );
        if controls_allowed {
            if let Some(adapter) = self.agent_adapter_config_by_id(adapter_id) {
                let values = AgentActionTemplateValues::from_vars(vars, cwd);
                actions.attach = self
                    .resolve_agent_attach_anywhere(&adapter, &values)
                    .is_some();
                actions.resume = self
                    .resolve_agent_resume_anywhere(&adapter, &values, &SessionOrigin::Host)
                    .is_some();
                actions.open_logs =
                    resolve_agent_detail_path(adapter_id, &adapter, &values).is_some();
            }
        }
        actions
    }

    fn visible_agent_text(&self, pane: &Arc<dyn Pane>) -> String {
        let dims = pane.get_dimensions();
        let start = dims.physical_top;
        let end = dims.physical_top + dims.viewport_rows.min(120) as isize;
        let mut text = String::new();
        // Physical lines, not logical ones: `get_logical_lines` walks *above*
        // `physical_top` to find the start of a wrapped line, so up to a
        // kilobyte of scrollback leaked into what the status scan treats as the
        // live screen. A running marker up there is not current.
        let (_first, lines) = pane.get_lines(start..end);
        for line in lines {
            text.push_str(&line_to_string(&line));
            text.push('\n');
        }
        text
    }

    fn relevant_agent_user_vars(vars: &HashMap<String, String>) -> Vec<(String, String)> {
        let mut relevant = vars
            .iter()
            .filter(|(key, _)| {
                key.starts_with("agent.")
                    || key.starts_with("agent_")
                    || matches!(key.as_str(), "WEZTERM_PROG" | "PROG")
            })
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect::<Vec<_>>();
        relevant.sort();
        relevant
    }

    /// Whether the given pane is currently detected as an agent pane.
    /// Exposed for the rich-input composer's agent-only gating.
    pub(crate) fn pane_is_agent(&self, pane: &Arc<dyn Pane>) -> bool {
        self.detect_agent_pane(pane).is_some()
    }

    /// Sample the pane's output sequence number and fold it into the cached
    /// burst bookkeeping, reporting whether the pane counts as busy.
    ///
    /// Called before the detection fast path so a burst is still tracked while
    /// cached state is being served; the sequence number is a plain counter, so
    /// this is cheap enough for the paint path.
    fn sample_pane_output_activity(&self, pane: &Arc<dyn Pane>) -> PaneOutputActivity {
        let pane_id = pane.pane_id();
        let seqno = pane.get_current_seqno();
        let now = Instant::now();
        let previous = self
            .agent_detection_cache
            .borrow()
            .get(&pane_id)
            .map(|entry| {
                (
                    entry.last_seqno,
                    entry.seqno_changed_at,
                    entry.seqno_active_since,
                )
            });
        let (changed_at, active_since) = match previous {
            // First sample: there is no previous number to compare against, so
            // the pane is neither busy nor idle yet.
            None => (None, None),
            Some((last, changed_at, active_since)) if last == seqno => (changed_at, active_since),
            Some((_, changed_at, active_since)) => {
                // A change close behind the last one continues that burst;
                // anything later starts a new one, so the min-run test measures
                // the current burst rather than the whole session.
                let continuing = changed_at
                    .is_some_and(|at| now.duration_since(at) < AGENT_OUTPUT_ACTIVITY_WINDOW);
                let active_since = if continuing {
                    active_since.or(Some(now))
                } else {
                    Some(now)
                };
                (Some(now), active_since)
            }
        };
        if let Some(entry) = self.agent_detection_cache.borrow_mut().get_mut(&pane_id) {
            entry.last_seqno = seqno;
            entry.seqno_changed_at = changed_at;
            entry.seqno_active_since = active_since;
        }
        // The focused pane's output is mostly the user's own keystrokes echoing
        // back, and its agent is being watched anyway.
        let busy = self.config.agent_ui.activity_from_output
            && !self.is_focused_active_pane(pane_id)
            && output_activity_is_busy(
                changed_at,
                active_since,
                now,
                AGENT_OUTPUT_ACTIVITY_WINDOW,
                AGENT_OUTPUT_ACTIVITY_MIN_RUN,
            );
        PaneOutputActivity {
            seqno,
            changed_at,
            active_since,
            busy,
        }
    }

    /// Whether a subagent is working inside the agent bound to this pane.
    ///
    /// Reads the herd state built earlier in the frame by
    /// `update_agent_herd_state`, so it is at most one frame old -- and it is
    /// only populated when `agent_ui.section.enabled`, which is why the
    /// output-activity signal has to stand on its own.
    fn pane_has_working_subagent(&self, pane_id: PaneId) -> bool {
        if !self.config.agent_ui.activity_from_subagents {
            return false;
        }
        // Freshness is re-checked here rather than trusted from the scan: the
        // status was computed against the clock at scan time and then cached,
        // so a slow or stalled scan kept escalating this pane long after the
        // subagent went quiet -- which is exactly how the ring got stuck.
        let now = SystemTime::now();
        self.agent_herd_state
            .borrow()
            .agents
            .iter()
            .filter(|agent| agent.pane_id == Some(pane_id))
            .any(|agent| {
                agent
                    .subagents
                    .iter()
                    .any(|sub| crate::agent_herd::subagent_is_working(sub, now))
            })
    }

    fn detect_agent_pane(&self, pane: &Arc<dyn Pane>) -> Option<AgentPaneState> {
        if !self.config.agent_ui.enabled {
            return None;
        }
        // The insight pane prints adapter names, status words and agent chrome
        // by definition, so visible-evidence detection would badge it as an
        // agent and then list it as one of the agents it is listing.
        // The insight pane no longer exists as a separate mux pane.

        let vars = pane.copy_user_vars();
        // Before the fast path below: a pane that is quietly producing output
        // has an unchanged title, process and viewport, so the cached entry
        // would be served without the burst ever being noticed.
        let activity = self.sample_pane_output_activity(pane);
        let foreground_process = pane.get_foreground_process_name(CachePolicy::AllowStale);
        let pane_title = pane.get_title();
        let dims = pane.get_dimensions();
        let mut visible_text = String::new();
        let mut visible_text_loaded = false;
        let program_status = pane.get_program_status();
        let subagent_working = self.pane_has_working_subagent(pane.pane_id());
        let cache_key = AgentDetectionCacheKey {
            foreground_process: foreground_process.clone(),
            pane_title: pane_title.clone(),
            relevant_user_vars: Self::relevant_agent_user_vars(&vars),
            viewport_top: dims.physical_top,
            viewport_rows: dims.viewport_rows,
            visible_fingerprint: 0,
            program_status: program_status_fingerprint(&program_status),
            subagent_working,
        };
        // Before either cache return below: a waiting agent sits on an
        // unchanged screen, so it is served from the cache for as long as it
        // waits, and an acknowledgement recorded only on the slow path never
        // happened — the glow came straight back after every visit.
        self.refresh_waiting_ack(pane.pane_id());
        let previous_entry = self
            .agent_detection_cache
            .borrow()
            .get(&pane.pane_id())
            .cloned();
        let previous_wait_notification = previous_entry
            .as_ref()
            .and_then(|entry| entry.last_wait_notification);

        // Fast path: if cheap fields are unchanged and the cache entry is fresh,
        // skip all adapter merging, visible-text loading, and FS probing.
        if let Some(entry) = previous_entry.as_ref() {
            let k = &entry.key;
            if k.foreground_process == cache_key.foreground_process
                && k.pane_title == cache_key.pane_title
                && k.relevant_user_vars == cache_key.relevant_user_vars
                && k.viewport_top == cache_key.viewport_top
                && k.viewport_rows == cache_key.viewport_rows
                && k.program_status == cache_key.program_status
                && k.subagent_working == cache_key.subagent_working
                && entry.detected_at.elapsed() < Duration::from_millis(500)
            {
                return entry.state.clone();
            }
        }

        let explicit_adapter_id = user_var(&vars, "agent.adapter").map(str::to_ascii_lowercase);
        let merged_adapters = self.merged_agent_adapters();
        let mut candidates: Vec<AgentIdentityCandidate> = Vec::new();
        if let Some(kind) = user_var(&vars, "agent.kind") {
            let resolved = AgentKind::from_hint_with_adapters(kind, &merged_adapters)
                .unwrap_or_else(|| AgentKind::from_user_var(kind));
            let adapter_id = explicit_adapter_id
                .clone()
                .or_else(|| resolved.config_key().map(ToString::to_string));
            candidates.push(AgentIdentityCandidate {
                signals: if explicit_adapter_id.is_some() { 2 } else { 1 },
                adapter_id,
                kind: resolved,
                evidence: AgentEvidence::UserVar,
            });
        }
        if self.config.agent_ui.detect_processes {
            candidates.extend(self.process_agent_candidate(foreground_process.as_deref()));
            candidates.extend(title_agent_candidates(
                &pane_title,
                merged_adapters.iter().cloned(),
            ));
        }
        if has_agent_metadata_evidence(&vars) {
            candidates.push(AgentIdentityCandidate {
                adapter_id: None,
                kind: AgentKind::Unknown("Agent".to_string()),
                evidence: AgentEvidence::Metadata,
                signals: 1,
            });
        }
        let explicit_status = user_var(&vars, "agent.status");
        let strongest = candidates.iter().map(|c| c.evidence).min();
        if should_load_visible_agent_text(
            strongest,
            self.config.agent_ui.detect_processes,
            explicit_status,
        ) {
            visible_text = self.visible_agent_text(pane);
            visible_text_loaded = true;
            let ambiguous = ambiguous_agent_patterns(&merged_adapters);
            candidates.extend(visible_agent_candidates(
                &visible_text,
                &merged_adapters,
                &ambiguous,
                self.config.agent_ui.visible_identity_signals as u32,
            ));
        }
        let visible_fingerprint = if visible_text_loaded {
            visible_text_fingerprint(&visible_text)
        } else {
            0
        };
        let cache_key = AgentDetectionCacheKey {
            visible_fingerprint,
            ..cache_key
        };
        if let Some(entry) = previous_entry
            .as_ref()
            .filter(|entry| agent_detection_cache_hit(entry, &cache_key))
        {
            return entry.state.clone();
        }
        let trust_visible = self.config.agent_ui.trust_visible_evidence;
        let mut fresh_identity = resolve_agent_identity(candidates);
        // Sticky detection: a pane previously detected as an agent should not
        // vanish because the identifying banner scrolled out of the visible
        // region, nor because the agent rewrote the pane title to name its
        // current task. Reusing only the *identity* (not the whole cached
        // state) keeps status, model and telemetry live.
        let sticky_identity = sticky_agent_identity(
            previous_entry.as_ref(),
            &cache_key,
            Instant::now(),
            trust_visible,
        );

        // Identity hysteresis: an established badge only changes on stronger
        // evidence, or on two consecutive detections agreeing. Otherwise a pane
        // that retitles itself every turn re-rolls its identity from whatever
        // brand token the new title happens to contain.
        let established = previous_entry
            .as_ref()
            .and_then(|entry| entry.state.as_ref())
            .and_then(|state| state.adapter_id.as_deref().map(|id| (id, state.evidence)));
        let mut pending_switch = previous_entry
            .as_ref()
            .and_then(|entry| entry.pending_switch.clone());
        if let Some(candidate) = fresh_identity.clone() {
            let candidate_id = candidate.adapter_id.as_deref();
            let disagrees = established
                .map(|(id, _)| Some(id) != candidate_id)
                .unwrap_or(false);
            let agreements = match (&mut pending_switch, candidate_id) {
                (Some((pending_id, count)), Some(id)) if pending_id == id => {
                    *count += 1;
                    *count
                }
                (_, Some(id)) if disagrees => {
                    pending_switch = Some((id.to_string(), 1));
                    1
                }
                _ => {
                    pending_switch = None;
                    1
                }
            };
            if !agent_identity_switch_allowed(
                established,
                candidate_id,
                candidate.evidence,
                agreements,
            ) {
                // Hold the established identity for this frame; the counter
                // above decides whether the next one flips it. Substituted
                // explicitly rather than left to the sticky path, which would
                // return nothing for a title-derived identity whose title just
                // changed — blinking the badge off is worse than flipping it.
                fresh_identity = previous_entry
                    .as_ref()
                    .and_then(|entry| entry.state.as_ref())
                    .map(|state| AgentIdentityCandidate {
                        adapter_id: state.adapter_id.clone(),
                        kind: state.kind.clone(),
                        evidence: state.evidence,
                        signals: 1,
                    });
            } else if !disagrees {
                pending_switch = None;
            }
        }

        // Program status records are trusted only on evidence from *this*
        // frame: a sticky identity carries the evidence of an earlier one, so
        // an agent killed without clearing its records would otherwise keep
        // its last `working` driving the pane after it.
        let proven_this_frame = fresh_identity.as_ref().is_some_and(|candidate| {
            matches!(
                candidate.evidence,
                AgentEvidence::UserVar | AgentEvidence::Process | AgentEvidence::VisibleChrome
            )
        });
        let evidence = fresh_identity
            .as_ref()
            .map(|candidate| candidate.evidence)
            .or(sticky_identity.as_ref().map(|sticky| sticky.evidence));
        // `agent.enable_control_actions` is the per-pane *opt-in*, checked in
        // `agent_control_actions_allowed`; it is deliberately not evidence, so a
        // pane cannot vouch for its own identity by asking for permission.
        let evidence_trusted = evidence.is_some_and(|evidence| evidence.is_trusted(trust_visible));
        let trusted_controls = evidence_trusted
            || sticky_identity
                .as_ref()
                .is_some_and(|sticky| sticky.trusted_controls);
        let control_actions_allowed = agent_control_actions_allowed(
            self.config.agent_ui.enable_control_actions,
            trusted_controls,
            &vars,
        );
        let evidence = evidence.unwrap_or(AgentEvidence::Metadata);

        let Some((adapter_id, kind)) = fresh_identity
            .map(|candidate| (candidate.adapter_id, candidate.kind))
            .or_else(|| sticky_identity.map(|sticky| (sticky.adapter_id, sticky.kind)))
        else {
            self.agent_detection_cache.borrow_mut().insert(
                pane.pane_id(),
                AgentDetectionCacheEntry {
                    key: cache_key,
                    state: None,
                    last_wait_notification: previous_wait_notification,
                    detected_at: Instant::now(),
                    status_at: Instant::now(),
                    status_held: false,
                    pending_switch: None,
                    waiting_since: None,
                    unseen_exited_since: None,
                    acknowledged_at: None,
                    focused_since: None,
                    first_seen_at: None,
                    done_ring_started_at: None,
                    last_seqno: activity.seqno,
                    seqno_changed_at: activity.changed_at,
                    seqno_active_since: activity.active_since,
                    spinner_line: None,
                    spinner_changed_at: None,
                },
            );
            return None;
        };
        let adapter = self.agent_adapter_config_by_id(adapter_id.as_deref());
        if adapter_id.is_some()
            && !adapter
                .as_ref()
                .map(|adapter| adapter.enabled)
                .unwrap_or(true)
        {
            self.agent_detection_cache.borrow_mut().insert(
                pane.pane_id(),
                AgentDetectionCacheEntry {
                    key: cache_key,
                    state: None,
                    last_wait_notification: previous_wait_notification,
                    detected_at: Instant::now(),
                    status_at: Instant::now(),
                    status_held: false,
                    pending_switch: None,
                    waiting_since: None,
                    unseen_exited_since: None,
                    acknowledged_at: None,
                    focused_since: None,
                    first_seen_at: None,
                    done_ring_started_at: None,
                    last_seqno: activity.seqno,
                    seqno_changed_at: activity.changed_at,
                    seqno_active_since: activity.active_since,
                    spinner_line: None,
                    spinner_changed_at: None,
                },
            );
            return None;
        }
        if adapter_id.is_none() && !self.agent_adapter_enabled(&kind) {
            self.agent_detection_cache.borrow_mut().insert(
                pane.pane_id(),
                AgentDetectionCacheEntry {
                    key: cache_key,
                    state: None,
                    last_wait_notification: previous_wait_notification,
                    detected_at: Instant::now(),
                    status_at: Instant::now(),
                    status_held: false,
                    pending_switch: None,
                    waiting_since: None,
                    unseen_exited_since: None,
                    acknowledged_at: None,
                    focused_since: None,
                    first_seen_at: None,
                    done_ring_started_at: None,
                    last_seqno: activity.seqno,
                    seqno_changed_at: activity.changed_at,
                    seqno_active_since: activity.active_since,
                    spinner_line: None,
                    spinner_changed_at: None,
                },
            );
            return None;
        }

        let cwd = pane_working_dir(pane);
        let previous_state = previous_entry
            .as_ref()
            .and_then(|entry| entry.state.as_ref());
        // A pane that publishes `agent.status` keeps the last word; the two
        // activity signals only ever escalate a status *inferred* from the
        // screen, which is the weakest evidence we have.
        let now = Instant::now();
        // Spinner motion is a cross-frame measurement, so the caller owns the
        // comparison and the inference only receives the verdict.
        let spinner_observed = visible_text_loaded
            .then(|| spinner_line_hash(&visible_text))
            .flatten();
        let (spinner, spinner_changed_at) = if visible_text_loaded {
            spinner_motion(
                spinner_observed,
                previous_entry.as_ref().and_then(|entry| entry.spinner_line),
                previous_entry
                    .as_ref()
                    .and_then(|entry| entry.spinner_changed_at),
                now,
                AGENT_SPINNER_STALE_AFTER,
            )
        } else {
            // The screen was not read this frame, so there is nothing to
            // compare. Carry the previous observation rather than inventing
            // either motion or stillness.
            (
                SpinnerMotion::Frozen,
                previous_entry
                    .as_ref()
                    .and_then(|entry| entry.spinner_changed_at),
            )
        };
        let spinner_line = if visible_text_loaded {
            spinner_observed
        } else {
            previous_entry.as_ref().and_then(|entry| entry.spinner_line)
        };
        // `waiting_when_quiet` reclassifies a quiet adapter pane as waiting,
        // so it must only fire on identity evidence that proves the agent
        // binary really owns the pane. Visible-text evidence would badge a
        // pane that is merely *displaying* adapter-related text; a title
        // could just be prose.
        let strong_identity = matches!(
            evidence,
            AgentEvidence::UserVar | AgentEvidence::Process | AgentEvidence::VisibleChrome
        );
        // OSC 7501: the program's own report outranks anything read off the
        // screen. Only while this frame's identity proves the agent owns the
        // pane, though (see `proven_this_frame`). Status only -- never
        // evidence for control actions, which stay gated on
        // `trusted_controls`.
        let program_reading = if explicit_status.is_none() && proven_this_frame {
            program_status_reading(&program_status)
        } else {
            None
        };
        let (fresh_status, activity_escalated) = if explicit_status.is_some() {
            (AgentStatus::from_hint(explicit_status), false)
        } else if let Some(reading) = &program_reading {
            (reading.clone(), false)
        } else {
            let inferred = if visible_text_loaded {
                infer_agent_status_from_visible_text(
                    &visible_text,
                    adapter.as_ref(),
                    spinner,
                    strong_identity,
                )
            } else {
                AgentStatus::Unknown
            };
            let escalated = escalate_agent_status(
                inferred.clone(),
                activity.busy,
                subagent_working,
                visible_text_loaded && visible_text_awaits_choice(&visible_text),
            );
            let changed = escalated != inferred;
            (escalated, changed)
        };
        // The grace bridges flicker in a screen reading; a program that says
        // it stopped has stopped.
        let status = if program_reading.is_some() {
            fresh_status.clone()
        } else {
            stabilize_agent_status(
                fresh_status.clone(),
                previous_state.map(|state| state.status.clone()),
                previous_entry.as_ref().map(|entry| entry.status_at),
                now,
                AGENT_RUNNING_GRACE,
            )
        };
        // Only a *fresh* observation refreshes the grace window; carrying the
        // old timestamp forward is what makes the grace expire. This has to use
        // the same test as the stabilizer: refreshing on a reading that was
        // itself suppressed would restart the window on every frame and hold
        // `Running` forever, so a finished agent would never stop spinning.
        let status_at = if ends_run_only_after_grace(&fresh_status) {
            previous_entry
                .as_ref()
                .map(|entry| entry.status_at)
                .unwrap_or(now)
        } else {
            now
        };
        // A status the screen did not produce also has to be re-derived. The
        // activity window that justified an escalated `Running` expires on a
        // clock, not on a screen change, and a finished agent stops redrawing:
        // served from the content-keyed fast path, that `Running` would be
        // handed back for the rest of the session and the ring would never stop.
        let status_held = status_must_be_rederived(&status, &fresh_status, activity_escalated);
        let actions = self.agent_supported_actions(
            adapter_id.as_deref(),
            &vars,
            cwd.as_deref(),
            trusted_controls,
        );
        let model = user_var(&vars, "agent.model")
            .map(ToString::to_string)
            .or_else(|| {
                visible_text_loaded
                    .then(|| visible_model_hint(&visible_text, adapter.as_ref()))
                    .flatten()
            });
        let state = Some(AgentPaneState {
            adapter_id: adapter_id.clone(),
            kind,
            evidence,
            trusted_controls: control_actions_allowed,
            status,
            model,
            session_id: user_var(&vars, "agent.session_id")
                .or_else(|| user_var(&vars, "agent.session"))
                .map(ToString::to_string),
            attach_url: user_var(&vars, "agent.attach_url")
                .or_else(|| user_var(&vars, "agent.attach"))
                .map(ToString::to_string),
            cwd,
            input_tokens: parse_u64_var(&vars, "agent.input_tokens"),
            output_tokens: parse_u64_var(&vars, "agent.output_tokens"),
            cost: user_var(&vars, "agent.cost")
                .or_else(|| user_var(&vars, "agent.estimated_cost"))
                .map(ToString::to_string),
            activity: visible_text_loaded
                .then(|| visible_agent_activity(&visible_text))
                .flatten(),
            actions,
            program_reported: program_reading.is_some(),
        });
        let previous_status = previous_entry
            .as_ref()
            .and_then(|entry| entry.state.as_ref())
            .map(|state| state.status.clone());
        let (should_notify_waiting, last_wait_notification) = waiting_notification_update(
            self.config.agent_ui.waiting_notification,
            state.as_ref().unwrap().status.clone(),
            previous_status.clone(),
            previous_wait_notification,
            Instant::now(),
        );
        if should_notify_waiting {
            let label = state.as_ref().unwrap().kind.label().to_string();
            let notify_pane_id = pane.pane_id();
            promise::spawn::spawn_into_main_thread(async move {
                // No timeout: the point of this notification is that clicking it
                // takes you to the agent, and a banner that removes itself after
                // a couple of seconds cannot be clicked.
                wezterm_toast_notification::show_with_click(
                    wezterm_toast_notification::ToastNotification {
                        title: "Agent waiting".to_string(),
                        message: format!("{} is waiting for input", label),
                        url: None,
                        timeout: None,
                    },
                    crate::notification_focus::focus_pane_on_click(notify_pane_id),
                );
            })
            .detach();
        }

        // Waiting-queue bookkeeping. `waiting_since` is set on the first frame
        // a pane shows `WaitingForInput` and kept until the status moves on, so
        // re-prompts after the user already looked restart the timer cleanly.
        let is_waiting = state
            .as_ref()
            .map(|s| s.status == AgentStatus::WaitingForInput)
            .unwrap_or(false);
        let now = Instant::now();
        let previous_waiting_since = previous_entry.as_ref().and_then(|e| e.waiting_since);
        let waiting_since = next_waiting_since(previous_waiting_since, is_waiting, now);
        // Acknowledgement follows the episode, not the pane. A `None -> Some`
        // transition is a *new* prompt, so any earlier acknowledgement is stale
        // and the glow re-arms; while one episode persists the acknowledgement
        // carries over untouched.
        // Keeping the pane focused is the acknowledgement; that is recorded by
        // `refresh_waiting_ack` at the top of this function, which every route
        // to focus passes through, so this only carries the result over.
        let (acknowledged_at, focused_since) = if previous_waiting_since.is_none() {
            (None, None)
        } else {
            previous_entry
                .as_ref()
                .map(|e| (e.acknowledged_at, e.focused_since))
                .unwrap_or((None, None))
        };
        // Exited-unseen: the pane was an agent last time, is not anymore, and
        // the window was not focused when we noticed. Experimental; off unless
        // the user opts in.
        let prev_was_agent = previous_entry
            .as_ref()
            .and_then(|e| e.state.as_ref())
            .map(|s| !s.kind.is_unknown())
            .unwrap_or(false);
        let now_is_agent = state
            .as_ref()
            .map(|s| !s.kind.is_unknown())
            .unwrap_or(false);
        let unseen_exited_since = if !self.config.agent_ui.track_exited_unseen {
            None
        } else {
            next_unseen_exited_since(
                previous_entry.as_ref().and_then(|e| e.unseen_exited_since),
                prev_was_agent,
                now_is_agent,
                self.focused.is_none(),
                now,
            )
        };

        // Animation bookkeeping. `first_seen_at` tracks when the *agent*
        // appeared rather than when the pane did: a shell pane already holds a
        // cache entry by the time the user starts an agent in it, so keying the
        // slide-in on cache insertion would skip the common case.
        let first_seen_at = previous_entry
            .as_ref()
            .and_then(|entry| entry.state.as_ref().and(entry.first_seen_at))
            .unwrap_or(now);
        let previous_working = previous_status.as_ref().is_some_and(agent_is_working);
        // `WaitingForInput` counts as resolved: it is the usual end of a turn,
        // and for every agent whose status is inferred from the screen
        // `infer_agent_status_from_visible_text` never reports `Idle` or
        // `Exited` at all — without it the resolve ring could only ever play
        // for a pane that publishes `agent.status` itself.
        let resolved_now = matches!(
            state.as_ref().map(|s| &s.status),
            Some(AgentStatus::Idle)
                | Some(AgentStatus::Exited)
                | Some(AgentStatus::WaitingForInput)
        );
        let done_ring_started_at = if state.as_ref().is_some_and(|s| agent_is_working(&s.status)) {
            None
        } else if previous_working && resolved_now {
            Some(now)
        } else {
            previous_entry
                .as_ref()
                .and_then(|entry| entry.done_ring_started_at)
        };

        self.agent_detection_cache.borrow_mut().insert(
            pane.pane_id(),
            AgentDetectionCacheEntry {
                key: cache_key,
                state: state.clone(),
                last_wait_notification,
                detected_at: Instant::now(),
                status_at,
                status_held,
                pending_switch,
                waiting_since,
                unseen_exited_since,
                acknowledged_at,
                focused_since,
                first_seen_at: Some(first_seen_at),
                done_ring_started_at,
                last_seqno: activity.seqno,
                seqno_changed_at: activity.changed_at,
                seqno_active_since: activity.active_since,
                spinner_line,
                spinner_changed_at,
            },
        );
        // A waiting episode that began on this pass starts its dwell now, and
        // asks for the frame that completes it; the screen will not change.
        self.refresh_waiting_ack(pane.pane_id());
        // Runs at most once per pane per 500ms (the fast path above returns
        // before here), and names no pane content: ids, enums and whether the
        // screen was read at all.
        log::debug!(
            "agent detect: pane={} kind={} evidence={:?} status={} fresh={} \
             visible_text_loaded={} done_ring={}",
            pane.pane_id(),
            state
                .as_ref()
                .map(|s| s.kind.label())
                .unwrap_or("<not an agent>"),
            evidence,
            state
                .as_ref()
                .map(|s| s.status.label())
                .unwrap_or(AgentStatus::Unknown.label()),
            fresh_status.label(),
            visible_text_loaded,
            done_ring_started_at.is_some(),
        );
        // Keep the macOS dock badge live while the app is unfocused: waiting
        // transitions can happen at any time, not just around focus changes
        // (which is the only other place the badge is refreshed).
        if self.config.agent_ui.dock_badge && self.focused.is_none() {
            let count = if self.config.tgz_notifications.enabled {
                self.waiting_queue().len()
            } else {
                0
            };
            crate::macos_dock_badge::set_waiting_count(count);
        }
        state
    }

    /// Panes in the waiting queue, oldest entry first. The active pane of a
    /// focused window is excluded: looking at it is treated as having handled
    /// it (lazy acknowledge), so no hook is needed to clear the queue.
    /// Returns `(pane_id, entered_at)` pairs, `entered_at` `None` only for the
    /// degenerate sort key.
    pub(crate) fn waiting_queue(&self) -> Vec<(PaneId, Option<Instant>)> {
        let focused_active = self.focused_active_pane_id();
        let entries: Vec<WaitingQueueEntry> = {
            let cache = self.agent_detection_cache.borrow();
            cache
                .iter()
                .map(|(pane_id, entry)| {
                    (
                        *pane_id,
                        entry.waiting_since,
                        entry.unseen_exited_since,
                        entry.acknowledged_at,
                    )
                })
                .collect()
        };
        build_waiting_queue(entries, focused_active)
    }

    /// The active pane of this window, but only while the window has focus.
    /// `None` otherwise, so an unfocused window never suppresses its own queue.
    pub(crate) fn focused_active_pane_id(&self) -> Option<PaneId> {
        if self.focused.is_some() {
            self.get_active_pane_or_overlay().map(|p| p.pane_id())
        } else {
            None
        }
    }

    /// Whether `pane_id` is the pane the user is actually looking at right now.
    fn is_focused_active_pane(&self, pane_id: PaneId) -> bool {
        self.focused_active_pane_id() == Some(pane_id)
    }

    /// Mark a waiting pane as handled, so its glow and queue entry clear on this
    /// frame rather than on the next detection pass.
    ///
    /// The detection pass acknowledges the focused-active pane on its own, and
    /// that is what covers every other route to focus; this exists only so a
    /// click does not leave the row glowing until detection next runs.
    pub(crate) fn acknowledge_waiting_pane(&self, pane_id: PaneId) {
        let mut cache = self.agent_detection_cache.borrow_mut();
        if let Some(entry) = cache.get_mut(&pane_id) {
            if entry.waiting_since.is_some() && entry.acknowledged_at.is_none() {
                entry.acknowledged_at = Some(Instant::now());
                entry.focused_since = None;
            }
        }
    }

    /// Advance a waiting pane's focus dwell, recording the acknowledgement once
    /// it has been held for `agent_ui.waiting_ack_ms` (see [`next_waiting_ack`]).
    ///
    /// Runs on every detection call, cache hit or not, because a waiting agent
    /// is served from the cache for as long as it waits. Panes that are not
    /// waiting or already acknowledged return before the mux lookup, so the
    /// per-frame cost falls only on the few rows that still glow.
    fn refresh_waiting_ack(&self, pane_id: PaneId) {
        let pending = self
            .agent_detection_cache
            .borrow()
            .get(&pane_id)
            .is_some_and(|e| e.waiting_since.is_some() && e.acknowledged_at.is_none());
        if !pending {
            return;
        }
        let focused = self.is_focused_active_pane(pane_id);
        let dwell = Duration::from_millis(self.config.agent_ui.waiting_ack_ms);
        let settle_after = waiting_settle_after(self.config.agent_ui.waiting_settle_after_ms);
        let now = Instant::now();
        let due = {
            let mut cache = self.agent_detection_cache.borrow_mut();
            let Some(entry) = cache.get_mut(&pane_id) else {
                return;
            };
            let (mut focused_since, mut acknowledged_at) = next_waiting_ack(
                entry.waiting_since.is_some(),
                focused,
                entry.focused_since,
                entry.acknowledged_at,
                now,
                dwell,
            );
            // A wait nobody visited still ends: after `waiting_settle_after_ms`
            // it counts as seen, so the queue, the dock badge and the row all
            // settle together instead of one of them staying amber for days.
            if acknowledged_at.is_none()
                && waiting_settled_by_time(entry.waiting_since, settle_after, now)
            {
                acknowledged_at = Some(now);
                focused_since = None;
            }
            entry.focused_since = focused_since;
            entry.acknowledged_at = acknowledged_at;
            // `checked_add`: an absurd `waiting_ack_ms` must not panic the
            // paint path; it just never completes, like an infinite dwell.
            let dwell_due = focused_since.and_then(|since| since.checked_add(dwell));
            let settle_due = match (acknowledged_at, entry.waiting_since, settle_after) {
                (None, Some(since), Some(after)) => since.checked_add(after),
                _ => None,
            };
            [dwell_due, settle_due].iter().flatten().min().copied()
        };
        // WezTerm repaints on demand and this screen is not going to change,
        // so without this the frame that completes the dwell never comes.
        if let Some(due) = due {
            self.schedule_sidebar_frame(due);
        }
    }

    /// How long this agent's session has gone without a model request, once
    /// that is past `agent_ui.cache_cold_after_ms` ([`cache_cold_idle`]).
    /// Never while the agent works: it is making requests. Schedules the
    /// frame that shows the marker, and then one a minute so the time ticks.
    fn agent_cache_cold(&self, pane_id: PaneId, status: &AgentStatus) -> Option<Duration> {
        let after = cache_cold_after(self.config.agent_ui.cache_cold_after_ms)?;
        if matches!(status, AgentStatus::Running) {
            return None;
        }
        let last_turn_at = self
            .herd_tab_info
            .borrow()
            .get(&pane_id)
            .and_then(|info| info.last_turn_at)?;
        let now = SystemTime::now();
        let idle = now.duration_since(last_turn_at).ok()?;
        let minute = Duration::from_secs(60);
        let wait = match after.checked_sub(idle) {
            Some(left) if !left.is_zero() => left,
            _ => minute - Duration::from_secs(idle.as_secs() % 60),
        };
        if let Some(due) = Instant::now().checked_add(wait) {
            self.schedule_sidebar_frame(due);
        }
        cache_cold_idle(Some(last_turn_at), Some(after), now)
    }

    /// [`waiting_row_is_unseen`] for one pane, from its detection-cache entry.
    pub(crate) fn agent_waits_unseen(&self, pane_id: PaneId, status: &AgentStatus) -> bool {
        let waiting = matches!(status, AgentStatus::WaitingForInput);
        if !waiting {
            return false;
        }
        let (waiting_since, acknowledged_at) = self
            .agent_detection_cache
            .borrow()
            .get(&pane_id)
            .map(|entry| (entry.waiting_since, entry.acknowledged_at))
            .unwrap_or((None, None));
        let ui = &self.config.agent_ui;
        waiting_row_is_unseen(
            waiting,
            waiting_since,
            acknowledged_at,
            ui.waiting_settles_when_seen,
            waiting_settle_after(ui.waiting_settle_after_ms),
            Instant::now(),
        )
    }

    /// Raw queue flags for a single pane, used by the rail badge rendering.
    /// `(waiting, unseen_exited)` — does not apply the lazy-ack exclusion.
    pub(crate) fn pane_queue_state(&self, pane_id: PaneId) -> (bool, bool) {
        if let Some(entry) = self.agent_detection_cache.borrow().get(&pane_id) {
            (
                entry.waiting_since.is_some(),
                entry.unseen_exited_since.is_some(),
            )
        } else {
            (false, false)
        }
    }

    /// Total agent tokens (input + output) observed across this window's panes,
    /// for the collapsed-rail footer summary. `cost` is a free-form string and
    /// is intentionally not summed here.
    ///
    /// Two views of the same panes: what each pane reports through its user
    /// vars, and the herd's agents bound to a pane, whose counts also come
    /// from the vendor's transcript. The herd view carries the pane's own
    /// numbers wherever the transcript has none, so the larger sum is the
    /// more complete one; taking it also keeps the total from dropping to the
    /// pane-only figure while the herd list is still empty.
    pub(crate) fn agent_token_total(&self) -> u64 {
        let from_panes: u64 = self
            .agent_detection_cache
            .borrow()
            .values()
            .filter_map(|entry| entry.state.as_ref())
            .map(|state| state.input_tokens.unwrap_or(0) + state.output_tokens.unwrap_or(0))
            .sum();
        let from_herd: u64 = self
            .agent_herd_state
            .borrow()
            .agents
            .iter()
            .filter(|agent| agent.pane_id.is_some())
            .filter_map(herd_agent_tokens)
            .sum();
        from_panes.max(from_herd)
    }

    fn prune_agent_detection_cache(&self) {
        let mux = Mux::get();
        let Some(window) = mux.get_window(self.mux_window_id) else {
            self.agent_detection_cache.borrow_mut().clear();
            return;
        };
        let mut live = HashSet::new();
        for tab_idx in 0..window.count_tabs() {
            if let Some(tab) = window.get_tab_at_idx(tab_idx) {
                if let Some(pane) = tab.get_active_pane() {
                    live.insert(pane.pane_id());
                }
                for pos in tab.iter_panes_ignoring_zoom() {
                    live.insert(pos.pane.pane_id());
                }
            }
        }
        self.agent_detection_cache
            .borrow_mut()
            .retain(|pane_id, _| live.contains(pane_id));
    }

    pub(crate) fn agent_pane_summary(&self, pane: &Arc<dyn Pane>) -> String {
        let title = pane.get_title();
        let Some(agent) = self.detect_agent_pane(pane) else {
            return format!("Pane {}: {}", pane.pane_id(), title);
        };

        let mut lines = vec![
            format!("Agent: {}", agent.kind.label()),
            format!("Pane: {}", pane.pane_id()),
        ];
        if !title.trim().is_empty() {
            lines.push(format!("Title: {}", title.trim()));
        }
        lines.push(format!("Status: {}", agent.status.label()));
        if let Some(model) = agent.model {
            lines.push(format!("Model: {model}"));
        }
        if let Some(session_id) = agent.session_id {
            lines.push(format!("Session: {session_id}"));
        }
        if let Some(cwd) = agent.cwd {
            lines.push(format!("CWD: {}", cwd.display()));
        }
        if let Some(tokens) = agent.input_tokens {
            lines.push(format!("Input tokens: {tokens}"));
        }
        if let Some(tokens) = agent.output_tokens {
            lines.push(format!("Output tokens: {tokens}"));
        }
        if let Some(cost) = agent.cost {
            lines.push(format!("Cost: {cost}"));
        }
        lines.join("\n")
    }

    fn agent_pane_raw_conversation_text(&self, pane: &Arc<dyn Pane>) -> AgentRawTranscript {
        let dims = pane.get_dimensions();
        // Deliberately the bottom of the *buffer*, not of the scrolled
        // viewport: "Copy conversation" means the conversation, and deriving
        // this from the scroll position would make scrolling up silently
        // truncate the copy.
        let end = dims.physical_top + dims.viewport_rows as isize;
        let max_rows = self
            .config
            .agent_ui
            .copy_scrollback_lines
            .clamp(1, AGENT_TRANSCRIPT_MAX_ROWS) as isize;
        let start = agent_transcript_start(dims.scrollback_top, end, max_rows);
        let mut lines = Vec::new();

        // Read in chunks: a single call over a multi-thousand-row range clones
        // every `Line` in that range while holding the pane's terminal mutex.
        // `get_logical_lines` widens each chunk outwards to complete wrapped
        // lines, so chunks overlap; `next_row` drops the repeats.
        let mut next_row = start;
        for chunk in agent_transcript_chunks(start, end, AGENT_TRANSCRIPT_CHUNK_ROWS) {
            for logical in pane.get_logical_lines(chunk) {
                if logical.first_row < next_row {
                    continue;
                }
                next_row = logical.first_row + logical.physical_lines.len() as isize;
                lines.push(line_to_string(&logical.logical).trim_end().to_string());
            }
        }

        while lines
            .last()
            .map(|line| line.trim().is_empty())
            .unwrap_or(false)
        {
            lines.pop();
        }

        AgentRawTranscript {
            text: lines.join("\n"),
            clipped: start > dims.scrollback_top,
            head_is_session_start: dims.scrollback_top == 0 && start == 0,
        }
    }

    pub(crate) fn agent_pane_copy_payload(
        &self,
        pane: &Arc<dyn Pane>,
        action: &AgentCopyAction,
    ) -> AgentCopyPayload {
        if matches!(action, AgentCopyAction::Summary) {
            // No transcript read at all for the metadata action.
            return agent_copy_payload_from_raw(
                action,
                &AgentRawTranscript::default(),
                &self.agent_pane_summary(pane),
                None,
            );
        }

        let raw = self.agent_pane_raw_conversation_text(pane);
        let adapter = self
            .detect_agent_pane(pane)
            .and_then(|agent| self.agent_adapter_config_by_id(agent.adapter_id.as_deref()));
        agent_copy_payload_from_raw(
            action,
            &raw,
            &self.agent_pane_summary(pane),
            adapter.as_ref(),
        )
    }

    /// Text to copy plus the message that describes how it was obtained.
    ///
    /// Built per pane kind so the single copy sink stays kind-agnostic and the
    /// message stays a pure function of the payload.
    pub(crate) fn pane_copy_result(
        &mut self,
        pane: &Arc<dyn Pane>,
        action: &PaneCopyAction,
    ) -> PaneCopyResult {
        use crate::termwindow::tgz_secret_mask::{forced_redaction_note, redaction_note};
        // A "(no secrets)" row is the plain copy plus a redaction that does
        // not wait for `secret_masking.enabled`.
        let (plain, forced) = match action {
            PaneCopyAction::AgentRedacted(action) => (PaneCopyAction::Agent(action.clone()), true),
            PaneCopyAction::ShellRedacted(action) => (PaneCopyAction::Shell(*action), true),
            PaneCopyAction::Agent(_) | PaneCopyAction::Shell(_) => (action.clone(), false),
        };
        let mut result = self.pane_copy_payload_result(pane, &plain);
        let text = std::mem::take(&mut result.text);
        let (text, redacted, note) = if forced {
            let (text, redacted) = self.redact_always(&text);
            (text, redacted, forced_redaction_note(redacted))
        } else {
            let (text, redacted) = self.redact_for_copy_action(text);
            (text, redacted, redaction_note(redacted))
        };
        result.text = text;
        result.redacted = redacted;
        result.message.push_str(&note);
        result
    }

    fn pane_copy_payload_result(
        &self,
        pane: &Arc<dyn Pane>,
        action: &PaneCopyAction,
    ) -> PaneCopyResult {
        match action {
            PaneCopyAction::Agent(action) | PaneCopyAction::AgentRedacted(action) => {
                let payload = self.agent_pane_copy_payload(pane, action);
                PaneCopyResult {
                    message: agent_copy_toast_message(action, &payload),
                    text: payload.text,
                    // Keeps today's wording on agent panes byte-identical.
                    title: "Agent copy",
                    redacted: 0,
                }
            }
            PaneCopyAction::Shell(action) | PaneCopyAction::ShellRedacted(action) => {
                let payload = self.shell_pane_copy_payload(pane, *action);
                PaneCopyResult {
                    message: shell_copy_toast_message(*action, &payload),
                    text: payload.text,
                    title: "Copy",
                    redacted: 0,
                }
            }
        }
    }

    pub(crate) fn set_agent_feedback(&self, message: impl Into<String>) {
        self.agent_herd_state.borrow_mut().feedback = Some((message.into(), Instant::now()));
    }

    pub(crate) fn agent_resume_pane(&self, pane: &Arc<dyn Pane>) {
        let Some(agent) = self.detect_agent_pane(pane) else {
            self.set_agent_feedback("Agent no longer detected");
            return;
        };
        let Some(adapter_id) = agent.adapter_id.as_deref() else {
            self.set_agent_feedback("Resume unavailable: agent vendor unknown");
            crate::termwindow::tgz_notify::status(wezterm_toast_notification::ToastNotification {
                title: "Agent control".to_string(),
                message: "Resume is not configured for this agent".to_string(),
                url: None,
                timeout: Some(Duration::from_millis(2200)),
            });
            return;
        };
        let Some(adapter) = self.agent_adapter_config_by_id(Some(adapter_id)) else {
            self.set_agent_feedback("Resume unavailable: adapter missing");
            return;
        };
        if !agent.trusted_controls {
            self.set_agent_feedback("Resume blocked: enable trusted agent controls");
            crate::termwindow::tgz_notify::status(wezterm_toast_notification::ToastNotification {
                title: "Agent control".to_string(),
                message:
                    "Resume requires trusted agent evidence or explicit agent_ui control enablement"
                        .to_string(),
                url: None,
                timeout: Some(Duration::from_millis(2600)),
            });
            return;
        }
        if !agent.actions.resume {
            self.set_agent_feedback("Resume unavailable: command missing");
            crate::termwindow::tgz_notify::status(wezterm_toast_notification::ToastNotification {
                title: "Agent control".to_string(),
                message: "Resume is not configured or its command is not on PATH".to_string(),
                url: None,
                timeout: Some(Duration::from_millis(2600)),
            });
            return;
        }
        let values = AgentActionTemplateValues::from_agent(&agent);
        let Some((argv, wsl_domain)) =
            self.resolve_agent_resume_anywhere(&adapter, &values, &SessionOrigin::Host)
        else {
            self.set_agent_feedback("Resume unavailable: command cannot be resolved");
            return;
        };
        let label = adapter_label(&adapter, adapter_id);
        self.spawn_command_with_title(
            &SpawnCommand {
                label: Some(format!("{label} Resume")),
                args: Some(argv),
                cwd: agent.cwd,
                domain: wsl_domain.unwrap_or(SpawnTabDomain::CurrentPaneDomain),
                ..Default::default()
            },
            SpawnWhere::NewTab,
            SpawnTitlePolicy::WhileForeground,
        );
        self.set_agent_feedback(format!(
            "Started {} resume",
            adapter_label(&adapter, adapter_id)
        ));
        crate::termwindow::tgz_notify::status(wezterm_toast_notification::ToastNotification {
            title: "Agent control".to_string(),
            message: format!("Started {label} resume in a new tab"),
            url: None,
            timeout: Some(Duration::from_millis(2200)),
        });
    }

    pub(crate) fn agent_attach_pane(&self, pane: &Arc<dyn Pane>) {
        let Some(agent) = self.detect_agent_pane(pane) else {
            self.set_agent_feedback("Attach unavailable: agent no longer detected");
            return;
        };
        let Some(adapter_id) = agent.adapter_id.as_deref() else {
            self.set_agent_feedback("Attach unavailable: agent vendor unknown");
            return;
        };
        let Some(adapter) = self.agent_adapter_config_by_id(Some(adapter_id)) else {
            self.set_agent_feedback("Attach unavailable: adapter missing");
            return;
        };
        if !agent.trusted_controls {
            self.set_agent_feedback("Attach blocked: enable trusted agent controls");
            crate::termwindow::tgz_notify::status(wezterm_toast_notification::ToastNotification {
                title: "Agent control".to_string(),
                message:
                    "Attach requires trusted agent evidence or explicit agent_ui control enablement"
                        .to_string(),
                url: None,
                timeout: Some(Duration::from_millis(2600)),
            });
            return;
        }
        if !agent.actions.attach {
            self.set_agent_feedback("Attach unavailable: no attach URL or command");
            crate::termwindow::tgz_notify::status(wezterm_toast_notification::ToastNotification {
                title: "Agent control".to_string(),
                message:
                    "Attach is not configured, missing an attach URL, or its command is not on PATH"
                        .to_string(),
                url: None,
                timeout: Some(Duration::from_millis(2600)),
            });
            return;
        }
        let values = AgentActionTemplateValues::from_agent(&agent);
        let Some((argv, wsl_domain)) = self.resolve_agent_attach_anywhere(&adapter, &values) else {
            self.set_agent_feedback("Attach unavailable: command cannot be resolved");
            return;
        };
        let label = adapter_label(&adapter, adapter_id);
        self.spawn_command_with_title(
            &SpawnCommand {
                label: Some(format!("{label} Attach")),
                args: Some(argv),
                cwd: agent.cwd,
                domain: wsl_domain.unwrap_or(SpawnTabDomain::CurrentPaneDomain),
                ..Default::default()
            },
            SpawnWhere::NewTab,
            SpawnTitlePolicy::WhileForeground,
        );
        self.set_agent_feedback(format!(
            "Started {} attach",
            adapter_label(&adapter, adapter_id)
        ));
        crate::termwindow::tgz_notify::status(wezterm_toast_notification::ToastNotification {
            title: "Agent control".to_string(),
            message: format!("Started {label} attach in a new tab"),
            url: None,
            timeout: Some(Duration::from_millis(2200)),
        });
    }

    pub(crate) fn agent_open_logs_for_pane(&self, pane: &Arc<dyn Pane>) {
        let Some(agent) = self.detect_agent_pane(pane) else {
            self.set_agent_feedback("Logs unavailable: agent no longer detected");
            return;
        };
        let Some(adapter_id) = agent.adapter_id.as_deref() else {
            self.set_agent_feedback("Logs unavailable: agent vendor unknown");
            crate::termwindow::tgz_notify::status(wezterm_toast_notification::ToastNotification {
                title: "Agent details".to_string(),
                message: "Details are not configured for this agent".to_string(),
                url: None,
                timeout: Some(Duration::from_millis(2200)),
            });
            return;
        };
        let Some(adapter) = self.agent_adapter_config_by_id(Some(adapter_id)) else {
            self.set_agent_feedback("Logs unavailable: adapter missing");
            return;
        };
        let detail_label = agent_detail_button_label(Some(adapter_id), Some(&adapter));
        let title = if detail_label == "Logs" {
            "Agent logs"
        } else {
            "Agent details"
        };
        if !agent.trusted_controls {
            self.set_agent_feedback(format!(
                "Opening {detail_label} blocked: enable trusted controls"
            ));
            crate::termwindow::tgz_notify::status(wezterm_toast_notification::ToastNotification {
                title: title.to_string(),
                message: format!(
                    "Opening {detail_label} requires trusted agent evidence or explicit agent_ui control enablement"
                ),
                url: None,
                timeout: Some(Duration::from_millis(2600)),
            });
            return;
        }
        if !agent.actions.open_logs {
            self.set_agent_feedback(format!("{detail_label} unavailable: path not found"));
            crate::termwindow::tgz_notify::status(wezterm_toast_notification::ToastNotification {
                title: title.to_string(),
                message: format!("{detail_label} are not configured or no details path exists"),
                url: None,
                timeout: Some(Duration::from_millis(2600)),
            });
            return;
        }
        let values = AgentActionTemplateValues::from_agent(&agent);
        let Some(path) = resolve_agent_detail_path(Some(adapter_id), &adapter, &values) else {
            self.set_agent_feedback(format!("{detail_label} unavailable: path not found"));
            return;
        };
        let url = if path.is_dir() {
            Url::from_directory_path(&path)
        } else {
            Url::from_file_path(&path)
        };
        match url {
            Ok(url) => {
                wezterm_open_url::open_url(url.as_str());
                self.set_agent_feedback(format!("Opening {}", path.display()));
                crate::termwindow::tgz_notify::status(
                    wezterm_toast_notification::ToastNotification {
                        title: title.to_string(),
                        message: format!("Opening {}", path.display()),
                        url: None,
                        timeout: Some(Duration::from_millis(2200)),
                    },
                );
            }
            Err(()) => {
                self.set_agent_feedback("Agent details path could not be opened");
                crate::termwindow::tgz_notify::status(
                    wezterm_toast_notification::ToastNotification {
                        title: title.to_string(),
                        message: "Agent details path could not be opened".to_string(),
                        url: None,
                        timeout: Some(Duration::from_millis(2200)),
                    },
                );
            }
        }
    }

    fn sidebar_row_height(&self) -> usize {
        use crate::termwindow::tgz_ui_text::UiFont;
        let cell = self.render_metrics.cell_size.height as usize;
        // The height of the sidebar's controls: the search field and the
        // footer buttons. One line of chrome text with room around it.
        let line = self.in_ui_area(crate::termwindow::tgz_ui_text::UiArea::Buttons, || {
            self.ui_line_height(UiFont::Regular)
        });
        match self.config.sidebar_tab_density {
            SidebarTabDensity::Comfortable => ((line * 1.9).ceil() as usize).max(cell + 8),
            SidebarTabDensity::Compact => ((line * 1.6).ceil() as usize).max(cell + 4),
        }
    }

    /// Height of a tab row: two lines of chrome text, or one when compact.
    fn sidebar_tab_row_height(&self) -> usize {
        use crate::termwindow::tgz_ui_text::UiFont;
        let (first, second) = self.in_ui_area(crate::termwindow::tgz_ui_text::UiArea::Tabs, || {
            (
                self.ui_line_height(UiFont::Medium),
                self.ui_line_height(UiFont::Small),
            )
        });
        match self.config.sidebar_tab_density {
            SidebarTabDensity::Comfortable => (first + second + first * 0.75).ceil() as usize,
            SidebarTabDensity::Compact => (first * 1.7).ceil() as usize,
        }
    }

    pub(crate) fn sidebar_search_matches(&self, query: &str) -> Vec<usize> {
        self.tab_bar
            .items()
            .iter()
            .filter_map(|entry| match entry.item {
                TabBarItem::Tab { tab_idx, .. } => {
                    let (title, metadata, _) = self.sidebar_tab_labels(tab_idx, &entry.title);
                    Some((tab_idx, title, metadata))
                }
                _ => None,
            })
            .filter(|(_, title, metadata)| self.sidebar_query_matches(title, metadata, query))
            .map(|(tab_idx, _, _)| tab_idx)
            .collect()
    }

    pub(crate) fn activate_first_sidebar_search_match(&mut self) {
        let Some(search) = &self.sidebar_search else {
            return;
        };
        if let Some(idx) = self.sidebar_search_matches(&search.query).first().copied() {
            self.activate_tab(idx as isize).ok();
        }
    }

    /// Every row the expanded sidebar list will draw, in order.
    ///
    /// One row per tab, plus an indented child row per pane for tabs that are
    /// split and expanded. This is the single source of truth for the list:
    /// the paint pass, the wheel-scroll clamp and the scrollbar all measure
    /// from it, so none of them can disagree about how long the list is.
    pub(crate) fn sidebar_rows(&self) -> Vec<SidebarRow> {
        let query = self
            .sidebar_search
            .as_ref()
            .map(|state| state.query.as_str());
        let tabs: Vec<SidebarTabInput> = self
            .tab_bar
            .items()
            .iter()
            .filter_map(|entry| {
                let TabBarItem::Tab { tab_idx, active } = entry.item else {
                    return None;
                };
                let (title, metadata, branch) = self.sidebar_tab_labels(tab_idx, &entry.title);
                Some(SidebarTabInput {
                    tab_idx,
                    active,
                    title,
                    metadata,
                    branch,
                    panes: self.sidebar_pane_rows_for_tab_idx(tab_idx),
                    subagents: self.sidebar_tab_subagents(tab_idx),
                })
            })
            .collect();

        if self.config.sidebar_tab_grouping == config::SidebarTabGrouping::Off {
            return assemble_sidebar_rows(tabs, &self.sidebar_expanded_tabs, query);
        }
        let ids = self.mux_tab_ids();
        let groups = self.tab_groups.borrow();
        let inputs: Vec<SidebarGroupInput> = groups
            .layout(&ids)
            .into_iter()
            .filter_map(|(group_idx, members)| {
                let group = groups.groups().get(group_idx)?;
                let tabs = members
                    .iter()
                    .filter_map(|id| ids.iter().position(|candidate| candidate == id))
                    .map(|tab_idx| {
                        let waiting = self.sidebar_agent_row_for_tab_idx(tab_idx).is_some_and(
                            |(pane_id, agent)| self.agent_waits_unseen(pane_id, &agent.status),
                        );
                        (tab_idx, waiting)
                    })
                    .collect();
                Some(SidebarGroupInput {
                    group_idx,
                    name: groups.display_name(&group.id),
                    collapsed: group.collapsed,
                    keep_when_empty: matches!(
                        group.id,
                        crate::termwindow::tgz_tab_groups::GroupId::Custom(_)
                    ),
                    tabs,
                })
            })
            .collect();
        drop(groups);
        assemble_grouped_sidebar_rows(tabs, inputs, &self.sidebar_expanded_tabs, query)
    }

    /// The project a folder belongs to, remembered for a few seconds so that
    /// placing tabs does not walk the filesystem on every frame.
    fn tab_group_root(&self, cwd: &Path) -> Option<PathBuf> {
        const TTL: Duration = Duration::from_secs(10);
        if let Some((at, root)) = self.tab_group_roots.borrow().get(cwd) {
            if at.elapsed() < TTL {
                return root.clone();
            }
        }
        let root = project_root_off_thread(cwd);
        let mut roots = self.tab_group_roots.borrow_mut();
        if roots.len() > 256 {
            roots.clear();
        }
        roots.insert(cwd.to_path_buf(), (Instant::now(), root.clone()));
        root
    }

    /// Places tabs that have no group yet, forgets closed ones, and queues a
    /// reorder of the mux tabs when the groups are not contiguous. Called once
    /// per paint; the reorder itself runs outside the paint.
    fn sync_tab_groups(&self) {
        let grouping = self.config.sidebar_tab_grouping;
        if grouping == config::SidebarTabGrouping::Off {
            return;
        }
        let auto = grouping == config::SidebarTabGrouping::Auto;
        let tabs: Vec<Arc<mux::tab::Tab>> = {
            let mux = Mux::get();
            let Some(window) = mux.get_window(self.mux_window_id) else {
                return;
            };
            let tabs = window.iter_tabs().cloned().collect();
            tabs
        };
        let ids: Vec<mux::tab::TabId> = tabs.iter().map(|tab| tab.tab_id()).collect();
        let pending: Vec<&Arc<mux::tab::Tab>> = {
            let groups = self.tab_groups.borrow();
            tabs.iter()
                .filter(|tab| groups.needs_root(tab.tab_id()))
                .collect()
        };
        let placed: Vec<(mux::tab::TabId, Option<PathBuf>)> = pending
            .into_iter()
            .map(|tab| {
                let root = tab
                    .get_active_pane()
                    .and_then(|pane| pane_probe_dir(&pane, &self.config))
                    .and_then(|cwd| self.tab_group_root(&cwd));
                (tab.tab_id(), root)
            })
            .collect();
        let mut groups = self.tab_groups.borrow_mut();
        for (tab, root) in placed {
            groups.assign(tab, root.as_deref(), auto);
        }
        groups.prune(&ids);
        let out_of_order = groups.desired_order(&ids) != ids;
        drop(groups);

        let dragging_tab = matches!(
            self.dragging.as_ref().map(|(item, _)| &item.item_type),
            Some(UIItemType::SidebarTab { .. })
        );
        if out_of_order && !dragging_tab && !self.tab_group_sync_pending.replace(true) {
            if let Some(window) = self.window.as_ref() {
                window.notify(TermWindowNotif::Apply(Box::new(|term_window| {
                    term_window.apply_tab_group_order();
                })));
            }
        }
    }

    /// Labels of the subagents working right now in the agent of this tab.
    fn sidebar_tab_subagents(&self, tab_idx: usize) -> Vec<String> {
        if !self.config.agent_ui.section.enabled {
            return vec![];
        }
        let Some((pane_id, _)) = self.sidebar_agent_row_for_tab_idx(tab_idx) else {
            return vec![];
        };
        self.herd_tab_info
            .borrow()
            .get(&pane_id)
            .map(|info| info.subagents.clone())
            .unwrap_or_default()
    }

    /// Height of a group header row.
    fn sidebar_header_row_height(&self) -> usize {
        let line = self.in_ui_area(crate::termwindow::tgz_ui_text::UiArea::Tabs, || {
            self.ui_line_height(crate::termwindow::tgz_ui_text::UiFont::SmallMedium)
        });
        (line * 1.8).ceil() as usize
    }

    /// Height of the one-line rows under a tab: its panes and subagents.
    fn sidebar_child_row_height(&self) -> usize {
        let line = self.in_ui_area(crate::termwindow::tgz_ui_text::UiArea::Tabs, || {
            self.ui_line_height(crate::termwindow::tgz_ui_text::UiFont::Regular)
        });
        let cell = self.render_metrics.cell_size.height as f32;
        (line * 1.6).max(cell + 4.).ceil() as usize
    }

    /// Height of each row of the expanded list, in order.
    fn sidebar_row_heights(&self, rows: &[SidebarRow]) -> Vec<f32> {
        let tab = self.sidebar_tab_row_height() as f32;
        let header = self.sidebar_header_row_height() as f32;
        let child = self.sidebar_child_row_height() as f32;
        rows.iter()
            .map(|row| match row {
                SidebarRow::GroupHeader { .. } => header,
                SidebarRow::Tab { .. } => tab,
                SidebarRow::Subagent { .. } | SidebarRow::Pane { .. } => child,
            })
            .collect()
    }

    /// The herd's name and context use for the agent in `pane_id`.
    fn sidebar_herd_tab_info(
        &self,
        pane_id: PaneId,
        vendor_label: &str,
    ) -> (Option<String>, Option<u8>) {
        let info = self.herd_tab_info.borrow();
        let Some(info) = info.get(&pane_id) else {
            return (None, None);
        };
        let name = herd_session_name(
            &info.name,
            info.session_id.as_deref(),
            vendor_label,
            info.model.as_deref(),
        );
        (name, info.context_percent)
    }

    /// Number of rows the list scrolls over.
    ///
    /// The collapsed rail draws icons per tab and has no pane children, so it
    /// counts tabs; the expanded list counts every row.
    fn sidebar_row_count(&self) -> usize {
        let collapsed = self.config.sidebar_auto_hide && !self.sidebar_auto_hide_open;
        let rows = self.sidebar_rows();
        if collapsed {
            rows.iter()
                .filter(|row| matches!(row, SidebarRow::Tab { .. }))
                .count()
        } else {
            rows.len()
        }
    }

    fn sidebar_query_matches(&self, title: &str, metadata: &[String], query: &str) -> bool {
        query_matches(title, metadata, query)
    }

    fn sidebar_agent_herd_metrics(
        &self,
        top: f32,
        height: f32,
        row_height: f32,
    ) -> Option<SidebarAgentHerdMetrics> {
        if !self.config.agent_ui.section.enabled
            || (self.config.sidebar_auto_hide && !self.sidebar_auto_hide_open)
        {
            return None;
        }

        let state = self.agent_herd_state.borrow();
        // Layout works in row positions; the expansion is stored by identity,
        // so resolve it against the list as it stands right now.
        let expanded_idx = state
            .expanded
            .as_ref()
            .and_then(|key| state.agents.iter().position(|agent| &agent.key() == key));
        let expanded_agent = expanded_idx.and_then(|idx| state.agents.get(idx));
        let show_activity = self.config.agent_ui.section.show_activity;
        let show_tokens = self.config.agent_ui.section.show_tokens;
        // Rows are sized from a terminal cell, which a larger
        // `sidebar_agents_font_size` would outgrow.
        let agents_line_h = (self.render_metrics.cell_size.height as f32).max(
            self.in_ui_area(crate::termwindow::tgz_ui_text::UiArea::Agents, || {
                self.ui_line_height(crate::termwindow::tgz_ui_text::UiFont::Regular)
            }),
        );
        let metrics = sidebar_agent_herd_metrics(
            agents_line_h,
            self.dimensions.dpi as f32 / 96.0,
            state.collapsed,
            state.agents.len(),
            None,
            show_activity,
            show_tokens,
            None,
        );
        let section_bottom = self.sidebar_bottom_controls_top(top, height, row_height);
        let mut list_top = top + INSET;
        list_top += row_height + GAP;
        let available_h = (section_bottom - list_top).max(0.);
        if available_h < metrics.header_h {
            return None;
        }

        Some(sidebar_agent_herd_metrics(
            agents_line_h,
            self.dimensions.dpi as f32 / 96.0,
            state.collapsed,
            state.agents.len(),
            expanded_agent,
            show_activity,
            show_tokens,
            Some(available_h - metrics.header_h),
        ))
    }

    fn sidebar_bottom_controls_top(&self, top: f32, height: f32, row_height: f32) -> f32 {
        sidebar_bottom_controls_top(top, height, row_height, self.sidebar_bottom_button_rows())
    }

    fn sidebar_tab_list_bottom(&self, top: f32, height: f32, row_height: f32) -> f32 {
        self.sidebar_bottom_controls_top(top, height, row_height)
            - self
                .sidebar_agent_herd_metrics(top, height, row_height)
                .map(|metrics| metrics.reserved_h())
                .unwrap_or(0.)
    }

    /// Every footer button in its row, shown or not, and whether the list
    /// comes from Lua (and so cannot be rearranged by hand). See
    /// `tgz_footer`.
    pub(crate) fn sidebar_footer_full_rows(&self) -> (tgz_footer::FooterRows, bool) {
        let max_row = self.sidebar_footer_max_per_row();
        if let Some(rows) = self.config.sidebar_footer.as_ref() {
            let rows = tgz_footer::normalize_footer_rows_capped(rows, false, max_row);
            if !rows.is_empty() {
                return (rows, true);
            }
        }
        let rows = match self.sidebar_footer_custom.as_ref() {
            // Not topped up with the buttons it lacks: one that is missing
            // was taken out on purpose, and the `+` brings it back.
            Some(rows) => tgz_footer::normalize_footer_rows_capped(rows, false, max_row),
            None => tgz_footer::default_footer_rows(),
        };
        // However it was dragged, New Tab keeps the bottom edge to itself.
        // A footer written in Lua is taken as written.
        let rows = tgz_footer::pin_new_tab_last(rows);
        // Widths from Lua fix the layout as much as rows from Lua do.
        (rows, !self.config.sidebar_footer_weights.is_empty())
    }

    /// Most buttons a footer row holds (`sidebar_footer_max_per_row`).
    pub(crate) fn sidebar_footer_max_per_row(&self) -> usize {
        tgz_footer::clamp_max_row_items(self.config.sidebar_footer_max_per_row)
    }

    /// The footer buttons' relative widths: from Lua when set there, else
    /// as dragged.
    pub(crate) fn sidebar_footer_effective_weights(&self) -> tgz_footer::FooterWeights {
        if self.config.sidebar_footer_weights.is_empty() {
            return self.sidebar_footer_weights.clone();
        }
        self.config
            .sidebar_footer_weights
            .iter()
            .filter_map(|(name, weight)| {
                Some((tgz_footer::item_from_loose_name(name)?, *weight as f32))
            })
            .collect()
    }

    /// Whether a footer button has something to offer right now: ssh with
    /// no host, Changes with the panel disabled, an agent that is not
    /// installed and a button of the user's with nothing to run do not.
    pub(crate) fn sidebar_footer_item_available(&self, item: SidebarFooterItem) -> bool {
        use SidebarFooterItem as I;
        let has_transport = |wanted: config::SshTransport| {
            self.ssh_quick_launch_entries()
                .iter()
                .any(|entry| entry.transport == wanted)
        };
        match item {
            I::Worktree
            | I::Agent
            | I::NewTab
            | I::Settings
            | I::CommandPalette
            | I::SplitRight
            | I::SplitDown
            | I::Layouts => true,
            I::Changes => self.config.diff_panel.enabled,
            I::Toolbelt => self.sidebar_toolbelt_toggle_shown(),
            I::SecureInput => self.sidebar_secure_input_toggle_shown(),
            // Always there: with no host yet it opens "New SSH connection".
            I::Ssh => true,
            I::Mosh => has_transport(config::SshTransport::Mosh),
            I::Et => has_transport(config::SshTransport::Et),
            I::Sessions | I::Usage => self.config.agent_ui.enabled,
            I::Tower => self.tower_available(),
            I::AgentLaunch(id) | I::AgentTab(id) => self
                .agent_launcher_entries()
                .iter()
                .any(|entry| entry.adapter_id == id),
            I::Custom(id) => self
                .config
                .sidebar_buttons
                .get(id)
                .is_some_and(|button| button.is_usable()),
        }
    }

    /// What a button of the user's shows: its label, or its id when it has
    /// none.
    pub(crate) fn sidebar_custom_button_label(&self, id: &str) -> String {
        self.config
            .sidebar_buttons
            .get(id)
            .map(|button| button.label.trim())
            .filter(|label| !label.is_empty())
            .unwrap_or(id)
            .to_string()
    }

    /// The buttons the `+` offers while customizing, with the name each
    /// goes by there: the library, then a pair per installed agent, then
    /// the user's own; without the ones already placed and the ones with
    /// nothing to offer.
    pub(crate) fn sidebar_footer_addable(&self) -> Vec<(SidebarFooterItem, String)> {
        let mut all: Vec<(SidebarFooterItem, String)> = tgz_footer::library_items()
            .filter_map(|item| Some((item, tgz_footer::library_name(item)?.to_string())))
            .collect();
        for entry in self.agent_launcher_entries().iter() {
            let named = |prefix: &str| {
                SidebarFooterItem::from_name(&format!("{prefix}{}", entry.adapter_id))
            };
            if let Some(item) = named("agent:") {
                all.push((item, entry.label.clone()));
            }
            if let Some(item) = named("agent-tab:") {
                all.push((item, format!("{} in a new tab", entry.label)));
            }
        }
        let mut ids: Vec<&String> = self.config.sidebar_buttons.keys().collect();
        ids.sort();
        for id in ids {
            if let Some(item) = SidebarFooterItem::from_name(&format!("custom:{id}")) {
                all.push((item, self.sidebar_custom_button_label(id)));
            }
        }
        let (rows, _) = self.sidebar_footer_full_rows();
        all.into_iter()
            .filter(|(item, _)| {
                !rows.iter().any(|row| row.contains(item))
                    && self.sidebar_footer_item_available(*item)
            })
            .collect()
    }

    /// The footer rows to draw: the buttons with something to offer.
    pub(crate) fn sidebar_footer_visible_rows(&self) -> tgz_footer::FooterRows {
        let available = |item: SidebarFooterItem| self.sidebar_footer_item_available(item);
        let (rows, _) = self.sidebar_footer_full_rows();
        let visible = tgz_footer::visible_footer_rows(&rows, available);
        if visible.is_empty() {
            // A Lua list of nothing but unavailable buttons: the sidebar
            // still needs its way to open a tab.
            tgz_footer::visible_footer_rows(&tgz_footer::default_footer_rows(), available)
        } else {
            visible
        }
    }

    /// Rows reserved below the tab list for the bottom buttons.
    ///
    /// Expanded: the create row plus the view strip. Collapsed:
    /// the "+" rail icon plus the agent launcher slot when an agent is
    /// installed, the Changes slot when the panel is enabled and the toolbelt
    /// slot when there is a toolbelt. Kept in one place so the paint pass, the wheel-scroll
    /// clamp and the scrollbar cannot disagree.
    fn sidebar_bottom_button_rows(&self) -> f32 {
        let collapsed = self.config.sidebar_auto_hide && !self.sidebar_auto_hide_open;
        let ssh_present = !self.ssh_quick_launch_entries().is_empty();
        if collapsed {
            let mut rows = 1.;
            if self.agent_launcher_default().is_some() {
                rows += 1.;
            }
            if self.config.diff_panel.enabled {
                rows += 1.;
            }
            if self.sidebar_toolbelt_toggle_shown() {
                rows += 1.;
            }
            if self.sidebar_secure_input_toggle_shown() {
                rows += 1.;
            }
            if ssh_present {
                rows += 1.;
            }
            rows
        } else {
            // The footer's rows, plus the bar shown while customizing.
            self.sidebar_footer_visible_rows().len() as f32
                + if self.sidebar_footer_edit { 1. } else { 0. }
        }
    }

    fn sidebar_tab_row_capacity(&self) -> usize {
        let border = self.get_os_border();
        let width = self.sidebar_width();
        if width == 0 {
            return 0;
        }

        let top = border.top.get() as f32;
        let height = (self.dimensions.pixel_height as f32
            - border.top.get() as f32
            - border.bottom.get() as f32)
            .max(0.);
        let row_height = self.sidebar_row_height() as f32;
        let mut list_top = top + INSET;
        if width > 96 || !(self.config.sidebar_auto_hide && !self.sidebar_auto_hide_open) {
            list_top += row_height + GAP;
        }
        let list_height =
            (self.sidebar_tab_list_bottom(top, height, row_height) - list_top).max(0.);
        if self.config.sidebar_auto_hide && !self.sidebar_auto_hide_open {
            // The rail: one tile per tab, all the same height.
            return ((list_height + GAP) / (row_height + GAP)).floor() as usize;
        }
        // Rows differ in height, so "how many fit" depends on where the list
        // is scrolled to. What every caller wants from this number is the
        // scroll range, `total - capacity`, so that is what it encodes.
        let rows = self.sidebar_rows();
        let heights = self.sidebar_row_heights(&rows);
        rows.len() - sidebar_max_scroll_offset(&heights, list_height, GAP)
    }

    /// Set the open session dropdown's scroll offset; true when it moved.
    ///
    /// The sessions menu, the launcher and the SSH menu are mutually
    /// exclusive, so at most one of them is open and
    /// `sidebar_dropdown_scroll` describes it.
    fn set_sidebar_dropdown_offset(&mut self, next: usize) -> bool {
        let offset = if let Some(menu) = self
            .sessions_menu
            .as_mut()
            .or(self.agent_launch_menu.as_mut())
        {
            &mut menu.scroll_offset
        } else if let Some(menu) = self.ssh_launch_menu.as_mut() {
            &mut menu.scroll_offset
        } else {
            return false;
        };
        if *offset == next {
            false
        } else {
            *offset = next;
            true
        }
    }

    /// Scroll the open session dropdown by wheel notches, one row per notch.
    /// Same sign as `scroll_sidebar_tabs`: positive moves toward the top.
    pub(crate) fn scroll_sidebar_dropdown(&mut self, wheel_delta: isize) -> bool {
        let Some(scroll) = self.sidebar_dropdown_scroll else {
            return false;
        };
        let max_offset = scroll.geometry.max_offset;
        let Some(current) = self
            .sessions_menu
            .as_ref()
            .or(self.agent_launch_menu.as_ref())
            .map(|menu| menu.scroll_offset)
            .or(self.ssh_launch_menu.as_ref().map(|menu| menu.scroll_offset))
            .map(|offset| offset.min(max_offset))
        else {
            return false;
        };
        let step = wheel_delta.unsigned_abs().max(1);
        let next = if wheel_delta > 0 {
            current.saturating_sub(step)
        } else {
            current.saturating_add(step).min(max_offset)
        };
        self.set_sidebar_dropdown_offset(next)
    }

    /// A click on the dropdown's scroll track: one page toward the pointer.
    pub(crate) fn page_sidebar_dropdown_toward(&mut self, y: isize) -> bool {
        let Some(scroll) = self.sidebar_dropdown_scroll else {
            return false;
        };
        let page = scroll.page_rows as isize;
        let y = y as f32;
        if y < scroll.geometry.thumb_y {
            self.scroll_sidebar_dropdown(page)
        } else if y > scroll.geometry.thumb_y + scroll.geometry.thumb_h {
            self.scroll_sidebar_dropdown(-page)
        } else {
            false
        }
    }

    /// Dragging the dropdown's scroll thumb so its top sits at `thumb_top`.
    pub(crate) fn scroll_sidebar_dropdown_thumb_to(&mut self, thumb_top: isize) -> bool {
        let Some(next) = self
            .sidebar_dropdown_scroll
            .and_then(|scroll| scroll.geometry.offset_for_thumb_top(thumb_top as f32))
        else {
            return false;
        };
        self.set_sidebar_dropdown_offset(next)
    }

    /// Index of the "Resume session" row in the launcher dropdown while it is
    /// expanded, so expanding it can scroll the sessions into view. Must track
    /// the row order `paint_agent_launch_menu` builds: the agents (none of them
    /// expanded — only one row expands at a time), "Project root", "Agent
    /// insight", then this row.
    pub(crate) fn agent_launch_menu_resume_row(&self) -> usize {
        self.agent_launcher_entries().len() + 2
    }

    pub(crate) fn scroll_sidebar_tabs(&mut self, wheel_delta: isize) -> bool {
        let total = self.sidebar_row_count();
        let visible = self.sidebar_tab_row_capacity();
        let max_offset = total.saturating_sub(visible);
        if max_offset == 0 {
            let changed = self.sidebar_scroll_offset != 0;
            self.sidebar_scroll_offset = 0;
            return changed;
        }

        let step = wheel_delta.unsigned_abs().max(1);
        let next = if wheel_delta > 0 {
            self.sidebar_scroll_offset.saturating_sub(step)
        } else {
            self.sidebar_scroll_offset
                .saturating_add(step)
                .min(max_offset)
        };
        if next == self.sidebar_scroll_offset {
            false
        } else {
            self.sidebar_scroll_offset = next;
            true
        }
    }

    fn sidebar_scroll_track_bounds(&self) -> Option<(f32, f32, usize, usize)> {
        if !self.config.sidebar_scroll_bar {
            return None;
        }

        let total = self.sidebar_row_count();
        let visible = self.sidebar_tab_row_capacity();
        if total <= visible || visible == 0 {
            return None;
        }

        let border = self.get_os_border();
        let top = border.top.get() as f32;
        let height = (self.dimensions.pixel_height as f32
            - border.top.get() as f32
            - border.bottom.get() as f32)
            .max(0.);
        let row_height = self.sidebar_row_height() as f32;
        let mut list_top = top + INSET;
        if self.sidebar_width() > 96
            || !(self.config.sidebar_auto_hide && !self.sidebar_auto_hide_open)
        {
            list_top += row_height + GAP;
        }
        let list_height =
            (self.sidebar_tab_list_bottom(top, height, row_height) - list_top).max(0.);
        let list_top = list_top + SIDEBAR_SCROLLBAR_INSET_Y;
        let list_height = list_height - SIDEBAR_SCROLLBAR_INSET_Y * 2.;
        if list_height <= 0. {
            None
        } else {
            Some((list_top, list_height, visible, total))
        }
    }

    fn sidebar_scroll_geometry(&self) -> Option<SidebarScrollGeometry> {
        let (track_y, track_h, visible, total) = self.sidebar_scroll_track_bounds()?;
        SidebarScrollGeometry::new(
            track_y,
            track_h,
            visible,
            total,
            self.sidebar_scroll_offset,
            self.sidebar_row_height() as f32 * 0.75,
        )
    }

    fn sidebar_scroll_thumb_bounds(&self) -> Option<(f32, f32, usize)> {
        let geometry = self.sidebar_scroll_geometry()?;
        Some((geometry.thumb_y, geometry.thumb_h, geometry.max_offset))
    }

    pub(crate) fn scroll_sidebar_tabs_page_toward(&mut self, y: isize) -> bool {
        let Some((thumb_y, thumb_h, _)) = self.sidebar_scroll_thumb_bounds() else {
            return false;
        };
        if (y as f32) < thumb_y {
            self.scroll_sidebar_tabs(self.sidebar_tab_row_capacity() as isize)
        } else if (y as f32) > thumb_y + thumb_h {
            self.scroll_sidebar_tabs(-(self.sidebar_tab_row_capacity() as isize))
        } else {
            false
        }
    }

    pub(crate) fn scroll_sidebar_thumb_top_to(&mut self, thumb_top: isize) -> bool {
        let Some(geometry) = self.sidebar_scroll_geometry() else {
            return false;
        };

        let Some(next) = geometry.offset_for_thumb_top(thumb_top as f32) else {
            return false;
        };
        if next == self.sidebar_scroll_offset {
            false
        } else {
            self.sidebar_scroll_offset = next;
            true
        }
    }

    /// A tab's title, its metadata lines, and the git branch among them (if
    /// `sidebar_tab_metadata` shows it), which the row draws apart.
    fn sidebar_tab_labels(
        &self,
        tab_idx: usize,
        fallback_title: &Line,
    ) -> (String, Vec<String>, Option<String>) {
        let fallback = line_to_string(fallback_title).trim().to_string();
        let Some(tab) = Mux::get()
            .get_window(self.mux_window_id)
            .and_then(|window| window.get_tab_at_idx(tab_idx).cloned())
        else {
            return (fallback, Vec::new(), None);
        };
        let active_pane = tab.get_active_pane();
        let panes = tab.iter_panes_ignoring_zoom();
        let pane = active_pane
            .as_ref()
            .filter(|pane| !self.is_sidebar_utility_pane(pane))
            .cloned()
            .or_else(|| {
                panes
                    .iter()
                    .find(|pos| !self.is_sidebar_utility_pane(&pos.pane))
                    .map(|pos| pos.pane.clone())
            })
            .or(active_pane);
        // A WSL pane without OSC 7 reports the `wsl.exe` host's Windows home;
        // the agent session bound to it knows the real (Linux) directory.
        let wsl_cwd = pane
            .as_ref()
            .and_then(|pane| self.wsl_pane_session_cwd(pane));
        let probe_dir = match (&wsl_cwd, &pane) {
            (Some(linux), Some(pane)) => Mux::get()
                .get_domain(pane.domain_id())
                .and_then(|domain| wsl_paths::distro_for_domain(domain.domain_name(), &self.config))
                .and_then(|distro| wsl_paths::wsl_to_windows(&linux.to_string_lossy(), &distro)),
            (None, Some(pane)) => pane_probe_dir(pane, &self.config),
            _ => None,
        };
        let cwd = wsl_cwd.or_else(|| pane.as_ref().and_then(pane_working_dir));
        let git_branch = probe_dir.as_deref().and_then(vcs_branch_for);
        let command = pane
            .as_ref()
            .and_then(|pane| pane.get_foreground_process_name(CachePolicy::AllowStale))
            .map(|name| basename(&name));
        let tab_title = tab.get_title();
        let pane_title = pane.as_ref().map(|pane| pane.get_title());
        let app_title = pane
            .as_ref()
            .and_then(|pane| pane_app_title(pane, command.as_deref()));

        let title = match self.config.sidebar_tab_title_source {
            SidebarTabTitleSource::Title => {
                if tab_title.is_empty() {
                    fallback.clone()
                } else {
                    tab_title
                }
            }
            SidebarTabTitleSource::Command => command
                .clone()
                .filter(|cmd| !cmd.is_empty())
                .unwrap_or_else(|| fallback.clone()),
            SidebarTabTitleSource::WorkingDirectory => pane_title
                .as_deref()
                .and_then(|title| clean_live_title(title, &fallback, command.as_deref()))
                .or_else(|| clean_live_title(&tab_title, &fallback, command.as_deref()))
                .or(app_title)
                .or_else(|| cwd.as_deref().map(path_label).filter(|cwd| !cwd.is_empty()))
                .unwrap_or_else(|| fallback.clone()),
            SidebarTabTitleSource::GitBranch => git_branch
                .clone()
                .filter(|branch| !branch.is_empty())
                .unwrap_or_else(|| fallback.clone()),
        };

        let mut metadata = Vec::new();
        for field in &self.config.sidebar_tab_metadata {
            match field {
                SidebarTabMetadata::GitBranch => {
                    if let Some(branch) = &git_branch {
                        metadata.push(branch.clone());
                    }
                }
                SidebarTabMetadata::WorkingDirectory => {
                    if let Some(cwd) = &cwd {
                        metadata.push(path_label(cwd));
                    }
                }
            }
        }
        if self.config.agent_telemetry.enabled {
            if let Some(pane) = &pane {
                if let Some(agent) = self.detect_agent_pane(pane) {
                    metadata.extend(self.sidebar_agent_metadata(&agent));
                }
            }
        }
        if self.config.sidebar_show_ports {
            let ports = self.tab_listening_ports(tab.tab_id());
            metadata.extend(crate::termwindow::tgz_tab_status::ports_label(&ports));
        }
        if self.config.sidebar_show_pr_status {
            if let Some(pr) = self.tab_pull_request(probe_dir.as_deref(), git_branch.as_deref()) {
                metadata.push(pr.label());
            }
        }
        metadata.retain(|item| item != &title);
        metadata.dedup();
        let branch = git_branch
            .filter(|branch| metadata.contains(branch))
            .filter(|branch| !branch.is_empty());

        (title, metadata, branch)
    }

    /// The TCP ports the programs of tab `tab_id` listen on, from the last
    /// probe. Asks for a frame shortly after starting a refresh, so its answer
    /// shows.
    fn tab_listening_ports(&self, tab_id: mux::tab::TabId) -> Vec<u16> {
        let (ports, kicked) = crate::termwindow::tgz_tab_status::tab_ports(
            tab_id,
            crate::termwindow::tgz_tab_status::all_tab_panes,
        );
        if kicked {
            self.update_next_frame_time(Some(Instant::now() + Duration::from_secs(1)));
        }
        ports
    }

    /// The pull request of `branch`, as `gh` sees it from `dir`, from the last
    /// probe. `None` without `gh` on PATH.
    fn tab_pull_request(
        &self,
        dir: Option<&Path>,
        branch: Option<&str>,
    ) -> Option<crate::termwindow::tgz_tab_status::PrStatus> {
        let (dir, branch) = (dir?, branch?);
        let gh = commands::resolve_command_path("gh")?;
        let (pr, kicked) = crate::termwindow::tgz_tab_status::pr_for(&gh, dir, branch);
        if kicked {
            self.update_next_frame_time(Some(Instant::now() + Duration::from_secs(3)));
        }
        pr
    }

    /// Listening ports and pull request of tab `tab_idx`, for its menu.
    pub(crate) fn tab_ports_and_pr(
        &self,
        tab_idx: usize,
    ) -> (
        Vec<u16>,
        Option<crate::termwindow::tgz_tab_status::PrStatus>,
    ) {
        let Some(tab) = Mux::get()
            .get_window(self.mux_window_id)
            .and_then(|window| window.get_tab_at_idx(tab_idx).cloned())
        else {
            return (Vec::new(), None);
        };
        let ports = if self.config.sidebar_show_ports {
            self.tab_listening_ports(tab.tab_id())
        } else {
            Vec::new()
        };
        let pr = if self.config.sidebar_show_pr_status {
            tab.get_active_pane().and_then(|pane| {
                let dir = pane_probe_dir(&pane, &self.config)?;
                let branch = vcs_branch_for(&dir)?;
                self.tab_pull_request(Some(&dir), Some(&branch))
            })
        } else {
            None
        };
        (ports, pr)
    }

    /// Panes of `tab_idx` as sidebar child rows, in split order.
    ///
    /// Unlike `sidebar_primary_pane_for_tab_idx`, worktree panes are kept: a
    /// tab row summarizes one pane and should ignore the transient file
    /// picker, but the pane list is the place where every pane in the tab has
    /// to be reachable — including the picker, so it can be closed by hand if
    /// it ever outlives its fzf process.
    fn sidebar_pane_rows_for_tab_idx(&self, tab_idx: usize) -> Vec<SidebarRow> {
        let Some(tab) = Mux::get()
            .get_window(self.mux_window_id)
            .and_then(|window| window.get_tab_at_idx(tab_idx).cloned())
        else {
            return Vec::new();
        };

        tab.iter_panes_ignoring_zoom()
            .iter()
            .map(|pos| SidebarRow::Pane {
                pane_id: pos.pane.pane_id(),
                active: pos.is_active,
                label: self.sidebar_pane_label(&pos.pane),
                is_remote: self.pane_looks_remote_cached(&pos.pane),
                // A cache hit: these panes were already detected this frame,
                // by `sidebar_agent_panes_for_tab_idx`. Pane rows are only
                // built for expanded tabs, so the cost is bounded either way.
                agent: self.detect_agent_pane(&pos.pane),
            })
            .collect()
    }

    /// A pane that describes the tab's *tooling* rather than its work.
    ///
    /// Neither one has a working directory, a branch or a command worth
    /// showing, so neither may stand in for a tab in the sidebar.
    /// The one place that decides which toolbelt a pane gets, or `None` for a
    /// pane that gets none.
    ///
    /// `detect_agent_pane` is called exactly once here and its result travels
    /// in the returned kind, so no caller has to detect twice.
    /// What Copy surface, if any, a pane offers.
    ///
    /// `Agent` drives the floating strip. `Shell` drives the sidebar tab row's
    /// copy icon and nothing else — a plain pane has no floating strip, because
    /// there is no position on a full terminal grid where a box is not sitting
    /// on somebody's output.
    /// Where the Copy glyph's ink is centred, `(x, y)` in px from its cell's
    /// top-left corner.
    ///
    /// The Nerd Font icon is rasterised wider than one cell and anchored at the
    /// cell's left edge, so centring the *cell* in the hover box left the icon
    /// visibly right of centre, while the narrow `×` beside it looked fine.
    /// Measured from the glyph cache on every call rather than remembered: a
    /// measurement taken while the fallback font was still loading would
    /// otherwise stick, and shaping one glyph per visible row is cheap.
    /// The copy checkmark's current frame, if the latest copy matches.
    ///
    /// Also books the next frame: repaints are on demand, and a checkmark
    /// that did not ask for one would draw its first tile and freeze.
    fn copy_check_frame_where(
        &self,
        matches: impl FnOnce(&crate::termwindow::CopyFlash) -> bool,
    ) -> Option<CopyCheckFrame> {
        let flash = self.copy_flash.as_ref()?;
        let frame = copy_check_frame(flash.started.elapsed())?;
        if !matches(flash) {
            return None;
        }
        let next = next_agent_pulse_frame_due();
        let mut animation = self.has_animation.borrow_mut();
        if animation.map_or(true, |at| at > next) {
            *animation = Some(next);
        }
        Some(frame)
    }

    /// The checkmark for the toolbelt Copy button of `pane_id`.
    fn copy_check_for_pane(&self, pane_id: PaneId) -> Option<CopyCheckFrame> {
        self.copy_check_frame_where(|flash| flash.pane_id == pane_id)
    }

    /// The checkmark for the sidebar row of the tab at `tab_idx`. The mux
    /// lookup only runs while an animation is live, never at rest.
    fn copy_check_for_tab_idx(&self, tab_idx: usize) -> Option<CopyCheckFrame> {
        self.copy_check_frame_where(|flash| {
            let row_tab = Mux::get()
                .get_window(self.mux_window_id)
                .and_then(|window| window.get_tab_at_idx(tab_idx).map(|tab| tab.tab_id()));
            row_tab.is_some() && row_tab == flash.tab_id
        })
    }

    /// Draw the first `progress` of the checkmark in the `side`-sized box at
    /// `(x, y)`.
    fn paint_copy_check(
        &self,
        layers: &mut TripleLayerQuadAllocator,
        x: f32,
        y: f32,
        side: f32,
        progress: f32,
        color: LinearRgba,
    ) -> anyhow::Result<()> {
        let stroke = (side * COPY_CHECK_STROKE_RATIO).max(COPY_CHECK_STROKE_MIN_PX);
        // In sixteenths, so the stroke that draws itself in is a handful of
        // cached shapes rather than a new one per frame.
        let progress = (progress.clamp(0., 1.) * 16.).round() / 16.;
        let points = crate::termwindow::tgz_ui_text::partial_path(&COPY_CHECK_PATH, progress);
        self.paint_stroke(layers, 2, x, y, side, stroke, &points, color)
    }

    fn sidebar_copy_glyph_ink_center(&self) -> Option<(f32, f32)> {
        let style = self
            .fonts
            .match_style(&self.config, &CellAttributes::default());
        let font = self.fonts.resolve_font(style).ok()?;
        let window = self.window.as_ref()?.clone();
        let infos = font
            .shape(
                SIDEBAR_COPY_GLYPH,
                move || window.notify(TermWindowNotif::InvalidateShapeCache),
                crate::customglyph::BlockKey::filter_out_synthetic,
                None,
                wezterm_bidi::Direction::LeftToRight,
                None,
                None,
            )
            .ok()?;
        let info = infos.first()?;
        let glyph = self
            .render_state
            .as_ref()?
            .glyph_cache
            .borrow_mut()
            .cached_glyph(info, style, false, &font, &self.render_metrics, 1)
            .ok()?;
        let texture = glyph.texture.as_ref()?;
        let left = (glyph.x_offset + glyph.bearing_x).get() as f32;
        let width = texture.coords.size.width as f32 * glyph.scale as f32;
        // `screen_line`'s placement for a baseline-aligned glyph at scale 1.
        let top = self.render_metrics.cell_size.height as f32
            + self.render_metrics.descender.get() as f32
            - (glyph.y_offset + glyph.bearing_y).get() as f32;
        let height = texture.coords.size.height as f32 * glyph.scale as f32;
        Some((left + width * 0.5, top + height * 0.5))
    }

    /// Which copy action and menu the sidebar tab row's Copy icon uses for `pane`.
    ///
    /// Unlike [`Self::pane_toolbelt_kind`] this ignores
    /// `agent_ui.show_pane_toolbelt`: that switch is about the floating strip,
    /// and Copy no longer lives on the strip. An agent tab with the strip off
    /// still gets its agent copy menu here instead of an icon that does nothing.
    pub(crate) fn sidebar_copy_kind(&self, pane: &Arc<dyn Pane>) -> Option<PaneToolbeltKind> {
        if let Some(agent) = self.detect_agent_pane(pane) {
            return Some(PaneToolbeltKind::Agent(agent));
        }
        self.pane_toolbelt_kind(pane)
    }

    pub(crate) fn pane_toolbelt_kind(&self, pane: &Arc<dyn Pane>) -> Option<PaneToolbeltKind> {
        // `detect_agent_pane` already returns None when `agent_ui.enabled` is
        // off, which is correct: with agent awareness switched off every pane
        // is a plain pane and gets the plain-pane surface.
        if let Some(agent) = self.detect_agent_pane(pane) {
            // Deliberate asymmetry: an agent pane with the toolbelt switched
            // off gets *nothing*, not the shell strip. "Show the agent
            // toolbelt = off" means off.
            return self
                .config
                .agent_ui
                .show_pane_toolbelt
                .then_some(PaneToolbeltKind::Agent(agent));
        }

        if !self.config.pane_toolbelt.shell_copy {
            return None;
        }
        // An overlay stands in for the real pane in `get_pos_panes_for_tab`, so
        // without this the Copy icon offers to copy copy mode, the launcher, the
        // tab navigator, the debug REPL or the agent log. The agent gate used to
        // hide this: an overlay never matched as an agent.
        if self.pane_is_overlay(pane.pane_id()) {
            return None;
        }
        // A worktree/file-browser pane is a fork utility surface, not a shell
        // whose command output anyone reads.
        if self.is_sidebar_utility_pane(pane) {
            return None;
        }
        // No alt-screen gate. It existed because a box floating over vim is
        // noise, and the plain-pane strip no longer floats: an icon on the
        // sidebar row would blink out every time somebody opened a pager, and
        // `Copy pane` is meaningful on the alternate screen even though "last
        // command" is not.
        Some(PaneToolbeltKind::Shell)
    }

    /// True when `pane_id` names an overlay pane rather than a real one.
    fn pane_is_overlay(&self, pane_id: PaneId) -> bool {
        let is = |state: &OverlayState| state.pane.pane_id() == pane_id;
        self.tab_state
            .borrow()
            .values()
            .any(|state| state.overlay.as_ref().is_some_and(is))
            || self
                .pane_state
                .borrow()
                .values()
                .any(|state| state.overlay.as_ref().is_some_and(is))
    }

    fn is_sidebar_utility_pane(&self, pane: &Arc<dyn Pane>) -> bool {
        is_worktree_pane(pane)
    }

    /// Short human label for a pane row.
    ///
    /// An agent pane is named by its *session* — Claude's own `ai-title`, read
    /// off the herd — because the vendor is already spoken for by the row's
    /// coloured dot, and two Claude panes in one repo are otherwise identical.
    /// Everything else falls back through the same live-title chain the tab row
    /// uses. Nothing here may touch the disk: this runs per pane per frame,
    /// which is why the git branch (two file reads per ancestor directory) is
    /// deliberately absent.
    fn sidebar_pane_label(&self, pane: &Arc<dyn Pane>) -> String {
        if is_worktree_pane(pane) {
            return "Worktree".to_string();
        }
        let command = pane
            .get_foreground_process_name(CachePolicy::AllowStale)
            .map(|name| basename(&name))
            .filter(|name| !name.is_empty());
        if self.config.agent_ui.enabled {
            if let Some(agent) = self.detect_agent_pane(pane) {
                let vendor_label = agent.kind.label();
                // `None` for the command: `pane_app_title` title-cases it as a
                // last resort, which would answer "Vim" for a pane whose live
                // title is the informative part.
                return self
                    .sidebar_herd_session_name(pane.pane_id(), vendor_label)
                    .or_else(|| pane_app_title(pane, None))
                    .unwrap_or_else(|| vendor_label.to_string());
            }
        }
        let fallback = format!("pane {}", pane.pane_id());
        if let Some(title) = clean_live_title(&pane.get_title(), &fallback, command.as_deref()) {
            return title;
        }
        if let Some(cwd) = pane_working_dir(pane)
            .map(|cwd| path_label(&cwd))
            .filter(|cwd| !cwd.is_empty())
        {
            return cwd;
        }
        if let Some(command) = command {
            return command;
        }
        let title = pane.get_title();
        if title.trim().is_empty() {
            fallback
        } else {
            title
        }
    }

    /// The herd's name for the agent bound to `pane_id`.
    ///
    /// Looked up by pane id, never by position: the herd list is re-sorted
    /// attention-first and scoped to the active pane's project, so an index
    /// addresses a different agent from one frame to the next. A name that is
    /// only the session id or the vendor word is rejected — those are
    /// `join_sessions_with_panes`' own fallbacks and say nothing the row does
    /// not already say.
    ///
    /// Empty whenever the herd section is disabled, since that is what gates
    /// the refresh; the caller's remaining rungs cover it.
    fn sidebar_herd_session_name(&self, pane_id: PaneId, vendor_label: &str) -> Option<String> {
        let state = self.agent_herd_state.borrow();
        let agent = state
            .agents
            .iter()
            .find(|agent| agent.pane_id == Some(pane_id))?;
        herd_session_name(
            &agent.name,
            agent.session_id.as_deref(),
            vendor_label,
            agent.model.as_deref(),
        )
    }

    /// Remote check for pane rows, which run every frame.
    ///
    /// `pane_looks_remote` costs a `FetchImmediate` process lookup and must
    /// never be on the paint path. The domain check alone is free and catches
    /// the case the row marker exists for: a pane belonging to a wezterm SSH
    /// domain sitting next to a local agent.
    fn pane_looks_remote_cached(&self, pane: &Arc<dyn Pane>) -> bool {
        Mux::get()
            .get_domain(pane.domain_id())
            .is_some_and(|domain| domain.downcast_ref::<mux::ssh::RemoteSshDomain>().is_some())
    }

    /// Agent shown as a badge on this tab's row, and the pane it was found on
    /// so the caller can reach that pane's animation state.
    ///
    /// Badge-only: gated by `show_sidebar_badges`, which is a paint-time
    /// preference. Data paths must use [`Self::sidebar_agent_panes_for_tab_idx`]
    /// instead — turning a badge off may not switch off agent tracking.
    ///
    /// Scans every pane of the tab rather than only the primary one. The
    /// launcher splits agents into their own pane and the user routinely clicks
    /// back into the shell beside it; keying the row off the tab's *active*
    /// pane alone made the agent's dot and throbber ring vanish the moment the
    /// user looked away from it, while the herd section — which already scans
    /// all panes — still listed the same agent. Detection is cached per pane
    /// for 500ms, so the wider scan costs no extra work per frame.
    fn sidebar_agent_row_for_tab_idx(&self, tab_idx: usize) -> Option<(PaneId, AgentPaneState)> {
        if !self.config.agent_ui.show_sidebar_badges || !self.config.agent_ui.enabled {
            return None;
        }
        let primary = self
            .sidebar_primary_pane_for_tab_idx(tab_idx)
            .map(|pane| pane.pane_id());
        let mut agents: Vec<(PaneId, AgentPaneState)> = self
            .sidebar_agent_panes_for_tab_idx(tab_idx)
            .into_iter()
            .map(|(pane, state)| (pane.pane_id(), state))
            .collect();
        let ranked: Vec<(PaneId, AgentStatus, bool)> = agents
            .iter()
            .map(|(pane_id, state)| (*pane_id, state.status.clone(), Some(*pane_id) == primary))
            .collect();
        let chosen = pick_sidebar_agent_pane(&ranked)?;
        let index = agents.iter().position(|(pane_id, _)| *pane_id == chosen)?;
        Some(agents.swap_remove(index))
    }

    /// Every agent running in this tab, one entry per pane.
    ///
    /// The herd looks at all of a tab's panes, not just the primary one: the
    /// launcher opens agents into splits by default, and an agent in the second
    /// half of a split used to bind to no pane at all — so it rendered as
    /// "detached" and could not be focused or stopped.
    fn sidebar_agent_panes_for_tab_idx(
        &self,
        tab_idx: usize,
    ) -> Vec<(Arc<dyn Pane>, AgentPaneState)> {
        if !self.config.agent_ui.enabled {
            return Vec::new();
        }
        let Some(tab) = Mux::get()
            .get_window(self.mux_window_id)
            .and_then(|window| window.get_tab_at_idx(tab_idx).cloned())
        else {
            return Vec::new();
        };
        tab.iter_panes_ignoring_zoom()
            .into_iter()
            .filter(|pos| !self.is_sidebar_utility_pane(&pos.pane))
            .filter_map(|pos| {
                self.detect_agent_pane(&pos.pane)
                    .map(|agent| (pos.pane.clone(), agent))
            })
            .collect()
    }

    /// Phase to draw this agent's status dot at, or `None` when it must not
    /// animate.
    ///
    /// Registering a next-frame deadline is what keeps the pulse going, so the
    /// early returns are also the cost control: with nothing working, nothing is
    /// scheduled and the window falls back to event-driven repaints.
    fn agent_dot_pulse(&self, agent: &AgentPaneState) -> Option<f32> {
        if !self.sidebar_animation_gates().dot_pulse {
            return None;
        }
        // An agent blocked on you is the one the design most wants to look
        // alive, so it breathes on the same schedule as a working one; it just
        // does it in the amber `agent_status_dot_accent` picks for it.
        if !agent_is_working(&agent.status) && agent.status != AgentStatus::WaitingForInput {
            return None;
        }
        let period = Duration::from_millis(self.config.agent_ui.pulse_period_ms.clamp(400, 6000));
        self.schedule_sidebar_frame(next_agent_pulse_frame_due());
        Some(agent_pulse_phase(AGENT_PULSE_EPOCH.elapsed(), period))
    }

    /// Phase to pulse a herd row's status dot at, or `None` when it must not
    /// animate.
    ///
    /// Herd rows have no `PaneId` -- a session may never have been bound to a
    /// pane -- so they cannot use the per-row `AgentRowAnimation` state the
    /// way a tab row does. `agent_pulse_phase` is a pure function of elapsed
    /// time, so it works here anyway: same shared `AGENT_PULSE_EPOCH`, same
    /// `agent_ui.pulse_period_ms` and `dot_pulse` gate as [`Self::agent_dot_pulse`],
    /// so a herd dot and a tab-row dot for the same agent breathe in phase and
    /// respect the same animation opt-out. Only the `Working` display status
    /// pulses -- the caller is responsible for leaving the `NeedsApproval`
    /// (attention) pip untouched.
    ///
    /// Registering a next-frame deadline is what keeps the pulse going, so the
    /// early return for `working == false` is also the cost control: an
    /// all-idle herd list schedules nothing and falls back to event-driven
    /// repaints.
    fn agent_herd_dot_pulse(&self, working: bool) -> Option<f32> {
        if !working || !self.sidebar_animation_gates().dot_pulse {
            return None;
        }
        let period = Duration::from_millis(self.config.agent_ui.pulse_period_ms.clamp(400, 6000));
        self.schedule_sidebar_frame(next_agent_pulse_frame_due());
        Some(agent_pulse_phase(AGENT_PULSE_EPOCH.elapsed(), period))
    }

    /// The sidebar's resolved colours. See [`SidebarPalette`] for why this is
    /// not simply `TabBarColors`.
    pub(crate) fn sidebar_palette(&self) -> SidebarPalette {
        let user = &self.config.sidebar_colors;
        // `sidebar_colors.accent` is the cool ring stop, so everything that
        // derives from that stop (the settled hairline) follows it too.
        let mut ring_overrides = self.config.agent_ui.resolved_animations().colors;
        if user.accent.is_some() {
            ring_overrides.ring_b = user.accent;
        }
        let ring = RingColors::resolve(self.config.agent_ui.ring_colors, &ring_overrides);
        let palette = &self.config.resolved_palette;
        let from_window = || match (palette.background, palette.foreground) {
            (Some(bg), Some(fg)) => Some(SidebarPalette::from_window_colors(
                bg.to_linear(),
                fg.to_linear(),
                ring,
            )),
            _ => None,
        };
        let mut resolved = match self.config.sidebar_theme {
            SidebarTheme::Modern => SidebarPalette::modern(ring),
            SidebarTheme::Brand => SidebarPalette::brand(ring),
            SidebarTheme::Auto | SidebarTheme::FollowColorScheme => {
                match palette.tab_bar.as_ref() {
                    Some(colors) => SidebarPalette::from_tab_bar(colors, ring),
                    None => from_window().unwrap_or_else(|| SidebarPalette::modern(ring)),
                }
            }
        };
        // Controls are filled shapes, not outlined boxes: the outline takes
        // the resting fill's colour and so disappears into it.
        resolved.row_border = resolved.search_fill;
        resolved.apply_user_colors(user);
        resolved
    }

    /// A `sidebar_colors` entry that has no slot in [`SidebarPalette`]
    /// because its default is derived where it is drawn.
    pub(crate) fn user_chrome_color(
        &self,
        pick: impl Fn(&config::SidebarColorsConfig) -> Option<config::RgbaColor>,
    ) -> Option<LinearRgba> {
        pick(&self.config.sidebar_colors).map(|color| color.to_linear())
    }

    /// Which sidebar animations `agent_ui` allows. Focus deliberately does not
    /// enter into it: the whole point of a throbber is to be readable from
    /// another app, so by default the sidebar keeps animating in the background
    /// and pays for it via [`Self::schedule_sidebar_frame`].
    fn sidebar_animation_gates(&self) -> SidebarAnimationGates {
        SidebarAnimationGates::from_config(&self.config.agent_ui, system_reduce_motion())
    }

    /// Phase of a waiting agent's ring breathing, or `None` when it must
    /// stand still. Its own gate, not the dot pulse's: turning the dot pulse
    /// off must not also freeze the ring that says an agent needs you.
    fn agent_waiting_breathe(&self, agent: &AgentPaneState) -> Option<f32> {
        if !self.sidebar_animation_gates().waiting_breathe
            || agent.status != AgentStatus::WaitingForInput
        {
            return None;
        }
        let period = Duration::from_millis(self.config.agent_ui.pulse_period_ms.clamp(400, 6000));
        self.schedule_sidebar_frame(next_agent_pulse_frame_due());
        Some(agent_pulse_phase(AGENT_PULSE_EPOCH.elapsed(), period))
    }

    /// Register a next-frame deadline for a sidebar animation.
    ///
    /// Same deadline bookkeeping as `update_next_frame_time`, plus the
    /// `sidebar_wants_animation` opt-in that keeps `paint_impl` scheduling
    /// frames while the window is unfocused. Every animated sidebar element
    /// must go through here rather than calling `update_next_frame_time`
    /// directly, or it will stall the moment focus leaves the window.
    fn schedule_sidebar_frame(&self, next_due: Instant) {
        if self.sidebar_animation_gates().unfocused {
            self.sidebar_wants_animation.set(true);
        }
        self.update_next_frame_time(Some(next_due));
    }

    /// Rotation of the working-agent throbber, or `None` when this agent is not
    /// working. Registering the next frame here is the cost control: with
    /// nothing working, nothing is scheduled.
    fn agent_spin_phase(&self, status: &AgentStatus) -> Option<f32> {
        if !self.sidebar_animation_gates().working_ring || !agent_is_working(status) {
            return None;
        }
        self.schedule_sidebar_frame(next_agent_pulse_frame_due());
        Some(spin_phase(AGENT_PULSE_EPOCH.elapsed(), THROBBER_SPIN))
    }

    /// Opacity of the active tab's gradient rail.
    fn sidebar_rail_breathe(&self) -> f32 {
        if !self.sidebar_animation_gates().rail_breathe {
            return 1.;
        }
        self.schedule_sidebar_frame(next_agent_pulse_frame_due());
        RAIL_BREATHE_FLOOR
            + (1. - RAIL_BREATHE_FLOOR)
                * agent_pulse_phase(AGENT_PULSE_EPOCH.elapsed(), RAIL_BREATHE_PERIOD)
    }

    fn agent_row_animation(&self, pane_id: PaneId, status: &AgentStatus) -> AgentRowAnimation {
        let anim = self.agent_row_animation_impl(pane_id, status);
        // Fires only for rows that actually carry an agent, so the cost is
        // bounded by the number of agent panes, not the number of tabs.
        // Deliberately ids and status enums only — never pane text.
        if log::log_enabled!(log::Level::Debug) {
            let gates = self.sidebar_animation_gates();
            log::debug!(
                "sidebar agent row: pane={} status={} spin={:?} resolve={:?} settled={} \
                 waiting={} enter={:?} cached={} focused={} ring_preset={:?} gates={:?}",
                pane_id,
                status.label(),
                anim.spin,
                anim.resolve,
                anim.settled,
                anim.waiting,
                anim.enter,
                self.agent_detection_cache.borrow().contains_key(&pane_id),
                self.focused.is_some(),
                self.config.agent_ui.ring_colors,
                gates,
            );
        }
        anim
    }

    fn agent_row_animation_impl(&self, pane_id: PaneId, status: &AgentStatus) -> AgentRowAnimation {
        let mut anim = AgentRowAnimation::still();
        let (
            first_seen_at,
            done_ring_started_at,
            waiting_since,
            unseen_exited_since,
            acknowledged_at,
        ) = {
            let cache = self.agent_detection_cache.borrow();
            match cache.get(&pane_id) {
                Some(entry) => (
                    entry.first_seen_at,
                    entry.done_ring_started_at,
                    entry.waiting_since,
                    entry.unseen_exited_since,
                    entry.acknowledged_at,
                ),
                None => return anim,
            }
        };
        // Resolving the focused pane costs a mux lookup, and this runs once per
        // row per frame, so only a row that actually has something pending pays
        // for it; the timestamps decide every other row on their own.
        let queued = (waiting_since.is_some() || unseen_exited_since.is_some())
            && is_waiting_queued(
                (pane_id, waiting_since, unseen_exited_since, acknowledged_at),
                self.focused_active_pane_id(),
            );
        let gates = self.sidebar_animation_gates();
        // The settled hairline and the waiting glow are state, not motion, so
        // they survive the master switch and never ask for a frame.
        anim.settled = done_ring_started_at.is_some() && gates.resolve_ripple;
        anim.waiting = queued && gates.waiting_glow;
        if !gates.any_motion() {
            return anim;
        }

        if gates.agent_enter {
            if let Some(first_seen_at) = first_seen_at {
                let elapsed = first_seen_at.elapsed();
                let span = Duration::from_millis(AGENT_ENTER_MS);
                if elapsed < span {
                    anim.enter = EasingFunction::EaseOut
                        .evaluate_at_position(elapsed.as_secs_f32() / span.as_secs_f32())
                        .clamp(0., 1.);
                    self.schedule_sidebar_frame(next_agent_pulse_frame_due());
                }
            }
        }

        anim.spin = self.agent_spin_phase(status);
        if anim.spin.is_none() && gates.resolve_ripple {
            if let Some(started) = done_ring_started_at {
                let mut ease = ColorEase::new(
                    DONE_RING_IN_MS,
                    EasingFunction::EaseOut,
                    DONE_RING_OUT_MS,
                    EasingFunction::EaseOut,
                    Some(started),
                );
                // The local ease owns no state beyond this call; once it reports
                // completion the row stops asking for frames and keeps only the
                // static hairline.
                if let Some((intensity, _)) = ease.intensity_one_shot() {
                    anim.resolve = Some(intensity);
                    self.schedule_sidebar_frame(next_agent_pulse_frame_due());
                }
            }
        }
        anim.waiting = gates.waiting_glow && waiting_glow_survives(anim.spin, anim.resolve, queued);
        anim
    }

    pub(crate) fn sidebar_primary_pane_for_tab_idx(&self, tab_idx: usize) -> Option<Arc<dyn Pane>> {
        let tab = Mux::get()
            .get_window(self.mux_window_id)
            .and_then(|window| window.get_tab_at_idx(tab_idx).cloned())?;
        let active_pane = tab.get_active_pane();
        let panes = tab.iter_panes_ignoring_zoom();
        active_pane
            .as_ref()
            .filter(|pane| !self.is_sidebar_utility_pane(pane))
            .cloned()
            .or_else(|| {
                panes
                    .iter()
                    .find(|pos| !self.is_sidebar_utility_pane(&pos.pane))
                    .map(|pos| pos.pane.clone())
            })
            .or(active_pane)
    }

    /// Icon, colour, and the agent behind them, for one collapsed-rail tab.
    ///
    /// The agent is returned — with the pane it was detected on — rather than
    /// discarded so the rail can show the same ring treatments and status dot
    /// the expanded rows do: with the sidebar narrowed there is no title and no
    /// badge column, so without this the rail was the one place where a working
    /// agent looked exactly like an idle one. The pane id keys the per-row
    /// animation state (`agent_row_animation`), same as a tab row.
    fn sidebar_compact_tab_icon(
        &self,
        tab_idx: usize,
        title: &str,
    ) -> (String, LinearRgba, Option<(PaneId, AgentPaneState)>) {
        let pane = self.sidebar_primary_pane_for_tab_idx(tab_idx);
        // Same resolution the expanded row uses, so a tab whose agent is
        // working in a background split spins on the rail too. The symbol and
        // colour below still key off the primary pane, which is what the tab
        // is named after.
        let agent = self.sidebar_agent_row_for_tab_idx(tab_idx);
        let adapter = agent
            .as_ref()
            .and_then(|(_, state)| self.agent_adapter_config_by_id(state.adapter_id.as_deref()));
        let command = pane
            .as_ref()
            .and_then(|pane| pane.get_foreground_process_name(CachePolicy::AllowStale))
            .map(|name| basename(&name));
        let pane_title = pane.as_ref().map(|pane| pane.get_title());
        let symbol = compact_tab_symbol(
            title,
            tab_idx,
            agent.as_ref().map(|(_, state)| &state.kind),
            adapter.as_ref(),
            command.as_deref(),
            pane_title.as_deref(),
        );
        let color = compact_tab_color(
            title,
            tab_idx,
            agent.as_ref().map(|(_, state)| &state.kind),
            adapter.as_ref(),
            command.as_deref(),
            pane_title.as_deref(),
        );
        (symbol, color, agent)
    }

    fn sidebar_agent_metadata(&self, agent: &AgentPaneState) -> Vec<String> {
        let mut items = Vec::new();
        if !self.config.agent_telemetry.enabled {
            return items;
        }
        let fields = self.config.agent_telemetry.fields.clone();
        for field in &fields {
            match field {
                AgentTelemetryField::Kind => {
                    items.push(agent.kind.label().to_string());
                }
                AgentTelemetryField::Model => {
                    if let Some(value) = &agent.model {
                        items.push(value.clone());
                    }
                }
                AgentTelemetryField::Status => {
                    if agent.status != AgentStatus::Unknown {
                        items.push(agent.status.label().to_string());
                    }
                }
                AgentTelemetryField::InputTokens => {
                    if let Some(value) = agent.input_tokens {
                        items.push(format!("in {value}"));
                    }
                }
                AgentTelemetryField::OutputTokens => {
                    if let Some(value) = agent.output_tokens {
                        items.push(format!("out {value}"));
                    }
                }
                AgentTelemetryField::TotalTokens => {
                    if let (Some(input), Some(output)) = (agent.input_tokens, agent.output_tokens) {
                        items.push(format!("tokens {}", input + output));
                    }
                }
                AgentTelemetryField::EstimatedCost => {
                    if let Some(value) = &agent.cost {
                        items.push(format!("cost {value}"));
                    }
                }
            }
        }
        items
    }

    /// Forget the strips of the last paint and tidy the detection cache.
    /// Once per frame, before the strips are painted.
    pub fn begin_pane_toolbelts(&mut self) {
        self.prune_agent_detection_cache();
        self.pane_toolbelt_painted.clear();
    }

    /// The toolbelt of one pane, if it is an agent pane. Called for every
    /// visible pane, focused or not: an agent in the other half of a split
    /// is still running and still needs its Stop button.
    pub fn paint_pane_toolbelt(
        &mut self,
        layers: &mut TripleLayerQuadAllocator,
        pos: &PositionedPane,
    ) -> anyhow::Result<()> {
        // Switched off from the sidebar. Gated here rather than in
        // `pane_toolbelt_kind`, which also decides what the sidebar's Copy
        // icon opens: hiding the strip must not take that away.
        if self.pane_toolbelt_hidden {
            return Ok(());
        }
        // Agent panes only. A plain pane's Copy control lives on the sidebar tab
        // row, where it covers no output at all.
        let Some(kind @ PaneToolbeltKind::Agent(_)) = self.pane_toolbelt_kind(&pos.pane) else {
            return Ok(());
        };

        let cell_width = self.render_metrics.cell_size.width as usize;
        let _cell_height = self.render_metrics.cell_size.height as usize;
        let cell_w_f = self.render_metrics.cell_size.width as f32;
        let cell_h_f = self.render_metrics.cell_size.height as f32;
        // DPI-scaled geometry: the strip/button boxes must be derived from the
        // (DPI-scaled) font cell metrics, not just the unscaled layout
        // constants below, or the label glyphs spill outside the hand-drawn
        // rounded rects on HiDPI/Retina displays. Mirrors the dpi_scale idiom
        // used by paint_scrollbar_edge_overlay in paint.rs.
        let dpi_scale = (self.dimensions.dpi as f32 / 96.).clamp(1., 2.5);
        let vpad = 6. * dpi_scale;
        let strip_h = (cell_h_f + 2. * vpad).max(PANE_TOOLBELT_H * dpi_scale);
        let button_margin = 5. * dpi_scale;
        let button_inner_vpad = 4. * dpi_scale;
        let button_h = (cell_h_f + button_inner_vpad).min(strip_h - 2. * button_margin);
        let strip_radius = (RADIUS * dpi_scale).min(strip_h * 0.5);
        let button_radius = (5. * dpi_scale).min(button_h * 0.5);
        let pad_x = PAD_X * dpi_scale;
        let layout = pane_toolbelt_layout(&kind, dpi_scale);
        let dot_size = layout.dot_size;
        let (padding_left, padding_top) = self.padding_left_top();
        let tab_bar_height = if self.show_tab_bar && !self.sidebar_is_active() {
            self.tab_bar_pixel_height().unwrap_or(0.)
        } else {
            0.
        };
        let top_bar_height = if self.config.tab_bar_at_bottom {
            0.
        } else {
            tab_bar_height
        };
        let border = self.get_os_border();
        let pane_x = border.left.get() as f32 + padding_left + pos.left as f32 * cell_w_f;
        let pane_y =
            border.top.get() as f32 + top_bar_height + padding_top + pos.top as f32 * cell_h_f;
        let pane_rect = euclid::rect(
            pane_x,
            pane_y,
            pos.pixel_width as f32,
            pos.pixel_height as f32,
        );
        let offset = self.pane_toolbelt_offset;
        // A floating Changes panel covers this pane's top corner: keep the
        // strip, which carries the panel's own toggle, clear of it. A strip
        // the user dragged goes wherever they put it, so it gets the whole
        // pane to size itself against.
        let clear_w = self.diff_panel_clear_width(pane_x, pos.pixel_width as f32);
        let pane_w = if offset.is_some() {
            pos.pixel_width as f32
        } else {
            clear_w
        };
        let pane_h = pos.pixel_height as f32;
        if pane_w < 140. || pane_h < strip_h + FLOAT_GAP * 2. {
            return Ok(());
        }

        let agent = match &kind {
            PaneToolbeltKind::Agent(agent) => Some(agent),
            PaneToolbeltKind::Shell => None,
        };
        let adapter =
            agent.and_then(|agent| self.agent_adapter_config_by_id(agent.adapter_id.as_deref()));
        let mut buttons: Vec<(&str, PaneToolbeltAction)> = pane_toolbelt_buttons(
            &self.config.agent_ui,
            &kind,
            adapter.as_ref(),
            self.config.rich_input.enabled,
            self.config.rich_input.docked,
        );
        // Appended here rather than in `pane_toolbelt_buttons`: it is not an
        // agent capability. It is added before the emptiness check, not
        // after: with the default config an idle agent offers no button of
        // its own (Stop only exists while it runs), and a strip that came and
        // went with every turn read as the toolbelt breaking at random.
        if self.config.diff_panel.enabled {
            buttons.push(("Changes", PaneToolbeltAction::Diff));
        }
        if buttons.is_empty() {
            return Ok(());
        }

        let label_fallbacks = &layout.label_fallbacks;
        let label = label_fallbacks.first().cloned().unwrap_or_default();

        let side_room = if offset.is_some() {
            FLOAT_GAP * 2.
        } else {
            PANE_TOOLBELT_RIGHT_INSET + FLOAT_GAP
        };
        let max_tool_w = (pane_w - side_room).max(1.).min(PANE_TOOLBELT_MAX_W);
        // A shell strip has no dot, so it must not reserve the dot's gap either.
        let fixed_controls_w = pad_x * 2. + dot_size + if dot_size > 0. { FLOAT_GAP } else { 0. };
        let max_button_area = (max_tool_w - fixed_controls_w).max(0.);
        let mut visible_buttons = buttons
            .into_iter()
            .map(|(label, action)| {
                let width = pane_toolbelt_button_width(label, cell_width, dpi_scale);
                (label, action, width)
            })
            .collect::<Vec<_>>();
        trim_pane_toolbelt_buttons(&mut visible_buttons, max_button_area);
        if visible_buttons.is_empty() {
            return Ok(());
        }

        let button_area = pane_toolbelt_button_area(&visible_buttons);
        let label_target_w = (label.chars().count() as f32 * cell_w_f).min(280. * dpi_scale);
        let desired_w = (fixed_controls_w + button_area + FLOAT_GAP + label_target_w)
            .max(layout.min_w)
            .min(PANE_TOOLBELT_MAX_W);
        let tool_w = desired_w
            .min(max_tool_w)
            .max(fixed_controls_w + button_area);
        let (tool_x, tool_y) = pane_toolbelt_origin(
            pane_rect,
            clear_w,
            (tool_w, strip_h),
            self.config.agent_ui.toolbelt_position,
            offset,
            dpi_scale,
        );
        self.pane_toolbelt_painted.insert(
            pos.pane.pane_id(),
            PaneToolbeltGeometry {
                pane: pane_rect,
                strip: euclid::rect(tool_x, tool_y, tool_w, strip_h),
                dpi_scale,
            },
        );

        let sb = self.sidebar_palette();
        let fg = sb.text_active;
        let bg = sb.row_fill;
        let hover_bg = sb.pressed_fill;
        let pressed_bg = lerp_rgba(sb.row_fill, sb.text_active, 0.28);
        // The status dot is an agent signal; a plain pane has no status to show,
        // so `pane_toolbelt_layout` zeroes `dot_size` and the dot is skipped.
        let dot_accent = agent.map(|agent| {
            let accent = agent_status_dot_accent(
                &agent.status,
                adapter_color(adapter.as_ref(), &agent.kind),
                bg,
                None,
                sb.ring.pulse,
                sb.ring.waiting,
            );
            // The dot breathes while the agent works; the rest of the strip keeps
            // the steady accent so button text and borders do not shimmer.
            agent_status_dot_accent(
                &agent.status,
                accent,
                bg,
                self.agent_dot_pulse(agent),
                sb.ring.pulse,
                sb.ring.waiting,
            )
        });

        self.sidebar_rounded_fill(
            layers,
            1,
            euclid::rect(tool_x, tool_y, tool_w, strip_h),
            strip_radius,
            bg,
        )?;
        if let Some(dot_accent) = dot_accent {
            self.sidebar_pill_fill(
                layers,
                1,
                euclid::rect(
                    tool_x + pad_x,
                    tool_y + (strip_h - dot_size) * 0.5,
                    dot_size,
                    dot_size,
                ),
                dot_size * 0.5,
                dot_accent,
            )?;
        }

        let _palette = self.palette().clone();
        let gl_state = self.render_state.as_ref().unwrap();
        let _white_space = gl_state.util_sprites.white_space.texture_coords();
        let _filled_box = gl_state.util_sprites.filled_box.texture_coords();
        let render_text = |this: &mut Self,
                           layers: &mut TripleLayerQuadAllocator,
                           text: &str,
                           x: f32,
                           y: f32,
                           pixel_width: f32,
                           fg: LinearRgba,
                           default_bg: LinearRgba,
                           bold: bool|
         -> anyhow::Result<()> {
            let _ = default_bg;
            this.paint_chrome_text(layers, text, x, y, pixel_width, fg, bold)
        };

        let button_start_x = tool_x + tool_w - pad_x - button_area;
        let label_x = tool_x + pad_x + dot_size + if dot_size > 0. { FLOAT_GAP } else { 0. };
        let label_w = button_start_x - FLOAT_GAP - label_x;
        // Whole cells that fit; pick the widest fallback that fits so the model
        // name never clips mid-word (e.g. "Claude agent opus" -> "Claude agent").
        let label_cols = (label_w / cell_w_f).max(0.) as usize;
        let fitted_label = label_fallbacks
            .iter()
            .find(|candidate| candidate.chars().count() <= label_cols)
            .cloned()
            .unwrap_or_else(|| label.clone());
        if !label_fallbacks.is_empty() && label_w >= (cell_width * 6) as f32 {
            render_text(
                self,
                layers,
                &fitted_label,
                label_x,
                tool_y + (strip_h - cell_h_f) * 0.5,
                label_w,
                fg,
                bg,
                false,
            )?;
        }

        // The dot and label are the grip: buttons fire on release, and a
        // release that ends a drag is swallowed, so a drag cannot start on
        // one of them.
        let handle_w = (button_start_x - FLOAT_GAP * 0.5 - tool_x).max(0.);
        if handle_w >= 1. {
            self.ui_items.push(UIItem {
                x: tool_x as usize,
                y: tool_y as usize,
                width: handle_w.ceil() as usize,
                height: strip_h.ceil() as usize,
                item_type: UIItemType::PaneToolbeltHandle {
                    pane_id: pos.pane.pane_id(),
                },
            });
        }

        let hovered_item = self
            .last_ui_item
            .as_ref()
            .map(|item| item.item_type.clone());
        let left_pressed = self.current_mouse_buttons.contains(&MousePress::Left);
        let mut button_x = button_start_x;
        let button_right_limit = tool_x + tool_w - pad_x;
        for (button_label, action, button_w) in visible_buttons {
            if button_x + button_w > button_right_limit + 0.5 {
                break;
            }
            let item_type = UIItemType::PaneToolbeltButton {
                pane_id: pos.pane.pane_id(),
                action: action.clone(),
            };
            let hovered = hovered_item.as_ref() == Some(&item_type);
            let pressed =
                hovered && left_pressed && self.pressed_ui_item.as_ref() == Some(&item_type);
            let button_bg = if pressed {
                pressed_bg
            } else if hovered {
                hover_bg
            } else {
                lerp_rgba(sb.row_fill, sb.text_active, 0.08)
            };
            let offset = if pressed { 1. } else { 0. };
            // Button box is centered within the strip and sized to enclose
            // the (DPI-scaled) glyph height; hit-rect below must track this
            // exact rect so clicks keep landing on the drawn box.
            let button_box_y = tool_y + (strip_h - button_h) * 0.5;
            self.sidebar_rounded_fill(
                layers,
                1,
                euclid::rect(button_x, button_box_y + offset, button_w, button_h),
                button_radius,
                button_bg,
            )?;
            let button_fg = contrast_label_color(button_bg, sb.text_active);
            let button_side_pad = PANE_TOOLBELT_BUTTON_PAD_X * dpi_scale * 0.5;
            // After a copy from this pane's menu the label gives way to a
            // checkmark in the label's colour. The button keeps its width, so
            // nothing beside it moves.
            let check = if action == PaneToolbeltAction::CopyMenu {
                self.copy_check_for_pane(pos.pane.pane_id())
            } else {
                None
            };
            let label_alpha = check.map_or(1., |frame| frame.icon_alpha);
            if label_alpha > 0. {
                render_text(
                    self,
                    layers,
                    button_label,
                    button_x + button_side_pad,
                    button_box_y + offset + (button_h - cell_h_f) * 0.5,
                    (button_w - button_side_pad * 2.).max(1.),
                    button_fg.mul_alpha(label_alpha),
                    button_bg,
                    true,
                )?;
            }
            if let Some(frame) = check.filter(|frame| frame.check_alpha > 0.) {
                let side = (button_h * 0.8).min(button_w);
                self.paint_copy_check(
                    layers,
                    button_x + (button_w - side) * 0.5,
                    button_box_y + offset + (button_h - side) * 0.5,
                    side,
                    frame.draw,
                    button_fg.mul_alpha(frame.check_alpha),
                )?;
            }
            self.ui_items.push(UIItem {
                x: button_x as usize,
                y: button_box_y as usize,
                width: button_w.ceil() as usize,
                height: button_h.ceil() as usize,
                item_type,
            });
            button_x += button_w + FLOAT_GAP;
        }

        Ok(())
    }

    /// The Copy menu of a pane, opened from the agent toolbelt or from a tab
    /// row. Painted by the shared dropdown, like every other menu.
    pub fn paint_pane_copy_menu(
        &mut self,
        layers: &mut TripleLayerQuadAllocator,
    ) -> anyhow::Result<()> {
        let Some(menu) = self.pane_copy_menu.clone() else {
            return Ok(());
        };
        if Mux::get().get_pane(menu.pane_id).is_none() {
            self.pane_copy_menu = None;
            return Ok(());
        }

        let dpi_scale = (self.dimensions.dpi as f32 / 96.).clamp(1., 2.5);
        let menu_w = pane_copy_menu_width(
            menu.items.iter().map(|(label, _)| *label),
            self.render_metrics.cell_size.width as f32,
            12. * dpi_scale,
            dpi_scale,
            self.dimensions.pixel_width as f32,
        );
        // The toolbelt's button sits at the pane's right edge, so its menu grows
        // leftwards to stay off the window frame; the sidebar's sits at the
        // window's left edge, where growing leftwards would do the opposite.
        let anchor_x = if menu.opens_left {
            menu.x as f32 - menu_w + PANE_TOOLBELT_MIN_BUTTON_W
        } else {
            menu.x as f32
        };
        // Frozen at open time, see `PaneCopyMenuState::items`.
        let rows: Vec<SidebarDropdownRow> = menu
            .items
            .iter()
            .map(|(label, action)| SidebarDropdownRow {
                label: label.to_string(),
                dot_color: None,
                checkbox: None,
                divider_above: false,
                indent: false,
                trailing_chevron: false,
                trailing_hint: None,
                widget: None,
                inert: false,
                item_type: UIItemType::PaneCopyMenuItem {
                    pane_id: menu.pane_id,
                    action: action.clone(),
                },
            })
            .collect();
        self.paint_sidebar_dropdown(
            layers,
            anchor_x,
            menu.y as f32,
            menu_w / dpi_scale,
            true,
            &rows,
            None,
            None,
            0,
        )
    }

    /// Dropdown opened from the sidebar agent launch button: one row per
    /// installed agent (each expandable into a Split pane / Fullscreen / New
    /// tab submenu for that one launch), plus the sticky project-root
    /// toggle.
    /// Dropdown opened by the agent section's sessions button.
    ///
    /// Two flat groups: what the last run had open, then the sessions found on
    /// disk. The restore row is first because it is the coarse action — one
    /// click to get the whole workspace back — and the per-session list below is
    /// the fine one. Unlike the launcher dropdown the recent sessions are not
    /// behind an expander here: this menu exists to show them.
    pub fn paint_sessions_menu(
        &mut self,
        layers: &mut TripleLayerQuadAllocator,
    ) -> anyhow::Result<()> {
        let Some(menu) = self.sessions_menu.clone() else {
            // Every way of closing the menu ends here, so this is where its
            // search is forgotten.
            if !self.sessions_menu_query.is_empty() {
                self.sessions_menu_query.clear();
            }
            self.sessions_menu_search_active = false;
            return Ok(());
        };

        let query = self.sessions_menu_query.clone();
        let mut rows: Vec<SidebarDropdownRow> = Vec::new();
        // The search row leads the menu and stays put while the sessions
        // scroll under it. Its label is set once the width is known.
        rows.push(SidebarDropdownRow {
            label: String::new(),
            dot_color: None,
            checkbox: None,
            divider_above: false,
            indent: false,
            trailing_chevron: false,
            trailing_hint: None,
            widget: None,
            inert: true,
            item_type: UIItemType::SidebarSessionsSearch,
        });
        let restore_candidates = self
            .agent_restore_candidates()
            .filter(|_| query.trim().is_empty());
        let has_restore_row = restore_candidates.is_some();
        let resume_limit = self.agent_resume_menu_limit();
        if let Some(candidates) = restore_candidates {
            rows.push(SidebarDropdownRow {
                label: restore_row_label(&candidates, self.config.agent_ui.launcher.restore_shells),
                dot_color: None,
                checkbox: None,
                divider_above: false,
                indent: false,
                trailing_chevron: false,
                trailing_hint: None,
                widget: None,
                inert: false,
                item_type: UIItemType::SidebarAgentMenuRestoreLastWindow,
            });
        }

        if resume_limit > 0 {
            // `agent_resume_session_rows` builds rows for the launcher, where
            // they hang under an expander and are indented to show it. Here they
            // are a top-level group, so drop the indent and put the divider on
            // the first of them -- but only if something sits above it.
            let needs_divider = rows.len() > 1;
            let matching = self
                .agent_resume_session_rows()
                .into_iter()
                // A placeholder ("Scanning…") is not a session; it stays
                // only while nothing is being searched for.
                .filter(|row| {
                    if row.inert {
                        query.trim().is_empty()
                    } else {
                        session_label_matches(&self.session_row_haystack(row), &query)
                    }
                });
            for (index, row) in matching.enumerate() {
                rows.push(SidebarDropdownRow {
                    indent: false,
                    divider_above: needs_divider && index == 0,
                    ..row
                });
            }
        }

        if rows.len() == 1 && !query.trim().is_empty() {
            rows.push(SidebarDropdownRow {
                label: "No sessions match".to_string(),
                dot_color: None,
                checkbox: None,
                divider_above: false,
                indent: false,
                trailing_chevron: false,
                trailing_hint: None,
                widget: None,
                inert: true,
                item_type: UIItemType::SidebarAgentMenuResume,
            });
        }

        if rows.len() == 1 {
            // Nothing to restore and nothing on disk. An empty panel would look
            // broken, so say why.
            rows.push(SidebarDropdownRow {
                label: "No sessions to reopen".to_string(),
                dot_color: None,
                checkbox: None,
                divider_above: false,
                indent: false,
                trailing_chevron: false,
                trailing_hint: None,
                widget: None,
                inert: true,
                // Not hit-testable as a session: there is no index behind it.
                item_type: UIItemType::SidebarAgentMenuResume,
            });
        }

        // Session labels are prose, so size the panel to the longest one exactly
        // as the launcher's resume submenu does rather than truncating.
        let cell_w = self.render_metrics.cell_size.width as f32;
        let dpi = (self.dimensions.dpi as f32 / 96.0).clamp(1.0, 2.5);
        let longest_cols = rows
            .iter()
            .map(|row| unicode_column_width(&row.label, None))
            .max()
            .unwrap_or(0);
        let needed_cols = (longest_cols as f32 * cell_w + 64.0 * dpi) / dpi;
        let menu_w = AGENT_RESUME_MENU_W.max(needed_cols);
        rows[0].label = if query.is_empty() && !self.sessions_menu_search_active {
            "Search sessions\u{2026}".to_string()
        } else {
            // The caret follows the typing; a query too long for the field
            // is cut at its start by the row's own ellipsis rule.
            format!("{query}|")
        };
        // The restore row is there at once, the sessions arrive with the scan.
        // Pinned, so their arrival cannot move the restore row away from a
        // pointer already on its way to it.
        let expected_rows = rows.len().max(
            1 + usize::from(has_restore_row)
                + if resume_limit > 0 {
                    resume_limit + 1
                } else {
                    0
                },
        );
        let mut pin = DropdownPin {
            top: menu.pinned_top,
            expected_rows,
        };
        // Downward: the button sits in the agent section header, which is above
        // its rows, so there is room below and none above.
        let painted = self.paint_sidebar_dropdown(
            layers,
            menu.x as f32,
            menu.y as f32,
            menu_w,
            true,
            &rows,
            Some(menu.scroll_offset),
            Some(&mut pin),
            1,
        );
        if let Some(menu) = self.sessions_menu.as_mut() {
            menu.pinned_top = pin.top;
        }
        painted
    }

    /// Keys typed while the sessions dropdown is open edit its search.
    /// Returns true when the key was consumed.
    pub(crate) fn sessions_menu_key_input(
        &mut self,
        key: ::termwiz::input::KeyCode,
        modifiers: ::window::Modifiers,
        context: &dyn WindowOps,
    ) -> bool {
        use ::termwiz::input::KeyCode as KC;
        use ::window::Modifiers;
        if self.sessions_menu.is_none() {
            return false;
        }
        match key {
            KC::Escape => {
                // First the search, then the menu.
                if self.sessions_menu_query.is_empty() {
                    self.sessions_menu = None;
                } else {
                    self.sessions_menu_query.clear();
                }
            }
            KC::Backspace => {
                self.sessions_menu_query.pop();
            }
            KC::Enter => {
                let query = self.sessions_menu_query.clone();
                let first = self
                    .agent_resume_session_rows()
                    .into_iter()
                    .filter(|row| {
                        !row.inert && session_label_matches(&self.session_row_haystack(row), &query)
                    })
                    .find_map(|row| match row.item_type {
                        UIItemType::SidebarAgentMenuResumeSession {
                            index,
                            adapter_id,
                            session_id,
                        } => Some((index, adapter_id, session_id)),
                        _ => None,
                    });
                if let Some((index, adapter_id, session_id)) = first {
                    self.sessions_menu = None;
                    self.agent_launch_menu = None;
                    self.resume_agent_session(index, &adapter_id, &session_id, None);
                }
            }
            KC::Char(c)
                if !modifiers.intersects(Modifiers::CTRL | Modifiers::ALT | Modifiers::SUPER)
                    && !c.is_control() =>
            {
                self.sessions_menu_query.push(c);
                self.sessions_menu_search_active = true;
            }
            _ => return false,
        }
        if let Some(menu) = self.sessions_menu.as_mut() {
            menu.scroll_offset = 0;
        }
        context.invalidate();
        true
    }

    pub fn paint_agent_launch_menu(
        &mut self,
        layers: &mut TripleLayerQuadAllocator,
    ) -> anyhow::Result<()> {
        let Some(menu) = self.agent_launch_menu.clone() else {
            return Ok(());
        };
        let entries = self.agent_launcher_entries();
        // Don't bail when entries is empty: the "Tower" and "Resume session"
        // rows are useful even with no adapters configured, so the dropdown
        // stays open and shows them.

        const TARGET_ROWS: [(&str, AgentLaunchTarget); 3] = [
            ("Split pane", AgentLaunchTarget::SplitPane),
            ("Fullscreen", AgentLaunchTarget::Zoomed),
            ("New tab", AgentLaunchTarget::NewTab),
        ];

        let mut rows: Vec<SidebarDropdownRow> = Vec::new();
        for entry in entries.iter() {
            let expanded =
                menu.expanded.as_ref() == Some(&ExpandedMenuRow::Agent(entry.adapter_id.clone()));
            rows.push(SidebarDropdownRow {
                label: entry.label.clone(),
                dot_color: Some(entry.color),
                checkbox: None,
                divider_above: false,
                indent: false,
                trailing_chevron: true,
                trailing_hint: None,
                widget: None,
                inert: false,
                item_type: UIItemType::SidebarAgentMenuItem {
                    adapter_id: entry.adapter_id.clone(),
                },
            });
            if expanded {
                for (label, target) in TARGET_ROWS {
                    rows.push(SidebarDropdownRow {
                        label: label.to_string(),
                        dot_color: None,
                        checkbox: None,
                        divider_above: false,
                        indent: true,
                        trailing_chevron: false,
                        trailing_hint: None,
                        widget: None,
                        inert: false,
                        item_type: UIItemType::SidebarAgentMenuTarget {
                            adapter_id: entry.adapter_id.clone(),
                            target,
                            worktree: false,
                        },
                    });
                }
                if self.config.agent_ui.launcher.worktree.enabled {
                    rows.push(SidebarDropdownRow {
                        label: "In new worktree".to_string(),
                        dot_color: None,
                        checkbox: None,
                        divider_above: false,
                        indent: true,
                        trailing_chevron: false,
                        trailing_hint: None,
                        widget: None,
                        inert: false,
                        item_type: UIItemType::SidebarAgentMenuTarget {
                            adapter_id: entry.adapter_id.clone(),
                            target: AgentLaunchTarget::NewTab,
                            worktree: true,
                        },
                    });
                }
            }
        }
        rows.push(SidebarDropdownRow {
            label: "Project root".to_string(),
            dot_color: None,
            checkbox: Some(self.agent_launcher_project_root),
            divider_above: true,
            indent: false,
            trailing_chevron: false,
            trailing_hint: None,
            widget: None,
            inert: false,
            item_type: UIItemType::SidebarAgentMenuProjectRootToggle,
        });
        // Below the launch actions: this opens a whole tab rather than one
        // agent. Hidden where clicking it could do nothing.
        if self.tower_available() {
            rows.push(SidebarDropdownRow {
                label: "Tower".to_string(),
                dot_color: None,
                checkbox: None,
                divider_above: false,
                indent: false,
                trailing_chevron: false,
                trailing_hint: None,
                widget: None,
                inert: false,
                item_type: UIItemType::SidebarAgentMenuTower,
            });
        }

        // Past sessions. Unlike the agent rows above, which launch something
        // new, these continue something that already exists.
        let resume_expanded = menu.expanded.as_ref() == Some(&ExpandedMenuRow::ResumeSessions);
        if self.agent_resume_menu_limit() > 0 {
            rows.push(SidebarDropdownRow {
                label: "Resume session".to_string(),
                dot_color: None,
                checkbox: None,
                divider_above: false,
                indent: false,
                trailing_chevron: true,
                trailing_hint: None,
                widget: None,
                inert: false,
                item_type: UIItemType::SidebarAgentMenuResume,
            });
            if resume_expanded {
                rows.extend(self.agent_resume_session_rows());
            }
        }

        // Reopen everything the last window had. Top level rather than inside
        // the submenu above: it should not need discovering, and it stays useful
        // when `resume_menu_sessions` is 0. Reads only the snapshot loaded at
        // window creation — paint must not touch the filesystem.
        if let Some(candidates) = self.agent_restore_candidates() {
            rows.push(SidebarDropdownRow {
                label: restore_row_label(&candidates, self.config.agent_ui.launcher.restore_shells),
                dot_color: None,
                checkbox: None,
                divider_above: false,
                indent: false,
                trailing_chevron: false,
                trailing_hint: None,
                widget: None,
                inert: false,
                item_type: UIItemType::SidebarAgentMenuRestoreLastWindow,
            });
        }

        // The session labels are prose, not one-word commands, so the submenu
        // needs a wider panel than the launch rows do. Fit the panel to the
        // longest label so nothing is truncated.
        let cell_w = self.render_metrics.cell_size.width as f32;
        let dpi = (self.dimensions.dpi as f32 / 96.0).clamp(1.0, 2.5);
        let longest_cols = rows
            .iter()
            .map(|row| unicode_column_width(&row.label, None))
            .max()
            .unwrap_or(0);
        // insets from paint_sidebar_dropdown: row_text_inset (12) + chevron + pad.
        let needed_cols = (longest_cols as f32 * cell_w + 64.0 * dpi) / dpi;
        let menu_w = if resume_expanded {
            AGENT_RESUME_MENU_W
        } else {
            AGENT_LAUNCH_MENU_W
        }
        .max(needed_cols);
        self.paint_sidebar_dropdown(
            layers,
            menu.x as f32,
            menu.y as f32,
            menu_w,
            false,
            &rows,
            Some(menu.scroll_offset),
            None,
            0,
        )
    }

    /// Oldest last-write a listed session may have, from
    /// `resume_menu_max_age_days`; `None` when the age limit is off.
    fn agent_resume_menu_cutoff(&self) -> Option<SystemTime> {
        let days = self.config.agent_ui.launcher.resume_menu_max_age_days;
        if days == 0 {
            return None;
        }
        SystemTime::now().checked_sub(Duration::from_secs(u64::from(days) * 24 * 60 * 60))
    }

    /// How many past sessions the resume submenu may offer.
    /// Whether the launch dropdown offers the Tower row: only a build with
    /// `TGZ_TOWER=1` contains Tower, and even then Lua must switch it on.
    pub(crate) fn tower_available(&self) -> bool {
        cfg!(tgz_tower) && self.config.tower.enabled
    }

    fn agent_resume_menu_limit(&self) -> usize {
        self.config
            .agent_ui
            .launcher
            .resume_menu_sessions
            .min(MAX_RESUME_MENU_SESSIONS) as usize
    }

    /// Rows for the expanded resume submenu: the sessions, or why there are
    /// none yet.
    ///
    /// Never scans here — painting must not touch the filesystem. The scan is
    /// kicked off by the click that expands the row and lands in
    /// `agent_session_cache`, so a first open shows progress for a frame or two.
    /// What a session row is matched against when typing in the sessions
    /// menu: its label, and the session's first prompt and folder.
    fn session_row_haystack(&self, row: &SidebarDropdownRow) -> String {
        let UIItemType::SidebarAgentMenuResumeSession { index, .. } = &row.item_type else {
            return row.label.clone();
        };
        match self
            .agent_session_cache
            .as_ref()
            .and_then(|scan| scan.sessions.get(*index))
        {
            Some(session) => format!(
                "{} {} {}",
                row.label,
                session.first_prompt.as_deref().unwrap_or(""),
                session.cwd.to_string_lossy()
            ),
            None => row.label.clone(),
        }
    }

    fn agent_resume_session_rows(&self) -> Vec<SidebarDropdownRow> {
        let placeholder = |label: &str| SidebarDropdownRow {
            label: label.to_string(),
            dot_color: None,
            checkbox: None,
            divider_above: false,
            indent: true,
            trailing_chevron: false,
            trailing_hint: None,
            widget: None,
            inert: true,
            // Deliberately not a resume row: there is nothing to click, and a
            // hit-testable placeholder would resume an index that does not
            // exist.
            item_type: UIItemType::SidebarAgentMenuResume,
        };

        let Some(sessions) = self.agent_session_cache.as_ref().map(|scan| &scan.sessions) else {
            return vec![placeholder("Scanning…")];
        };
        if sessions.is_empty() {
            return vec![placeholder(if self.agent_session_scan_in_flight() {
                "Scanning…"
            } else {
                "No past sessions"
            })];
        }

        let adapters = self.merged_agent_adapters();
        let mut rows: Vec<SidebarDropdownRow> = sessions
            .iter()
            .enumerate()
            .map(|(index, session)| SidebarDropdownRow {
                label: session.menu_label(),
                dot_color: adapters
                    .iter()
                    .find(|(id, _)| id == &session.adapter_id)
                    .and_then(|(_, adapter)| adapter.color.as_deref())
                    .and_then(parse_adapter_color),
                checkbox: None,
                divider_above: false,
                indent: true,
                trailing_chevron: false,
                trailing_hint: None,
                widget: None,
                inert: false,
                item_type: UIItemType::SidebarAgentMenuResumeSession {
                    index,
                    adapter_id: session.adapter_id.clone(),
                    session_id: session.session_id.clone(),
                },
            })
            .collect();
        if self.agent_session_scan_in_flight() {
            // The first page is up and the rest of the month is still being
            // read; say so, or the short list reads as all there is.
            rows.push(placeholder("Loading older sessions…"));
        }
        rows
    }

    /// Dropdown opened by the chevron beside the sidebar new-tab button: the
    /// shells and domains available on this machine.
    pub fn paint_new_tab_menu(
        &mut self,
        layers: &mut TripleLayerQuadAllocator,
    ) -> anyhow::Result<()> {
        let Some(menu) = self.new_tab_menu.clone() else {
            return Ok(());
        };
        let entries = self.new_tab_menu_entries();
        if entries.is_empty() {
            self.new_tab_menu = None;
            return Ok(());
        }

        let mut previous_group = None;
        let rows: Vec<SidebarDropdownRow> = entries
            .iter()
            .enumerate()
            .map(|(index, entry)| {
                let divider_above = previous_group.is_some_and(|group| group != entry.group);
                previous_group = Some(entry.group);
                SidebarDropdownRow {
                    label: entry.label.clone(),
                    dot_color: None,
                    checkbox: None,
                    divider_above,
                    indent: false,
                    trailing_chevron: false,
                    trailing_hint: None,
                    widget: None,
                    inert: false,
                    item_type: UIItemType::SidebarNewTabMenuItem { index },
                }
            })
            .collect();
        let mut rows = rows;
        // Tabs that open as a set of panes: the user's own layouts, then the
        // presets, which arrange the tab you are in.
        let dropdown_row = |label: String, divider_above: bool, action| SidebarDropdownRow {
            label,
            dot_color: None,
            checkbox: None,
            divider_above,
            indent: false,
            trailing_chevron: false,
            trailing_hint: None,
            widget: None,
            inert: false,
            item_type: UIItemType::SidebarContextMenuItem { action },
        };
        for (idx, def) in self.config.tgz_layouts.iter().enumerate() {
            rows.push(dropdown_row(
                def.name.clone(),
                idx == 0,
                SidebarContextAction::OpenUserPaneLayout(idx),
            ));
        }
        rows.push(dropdown_row(
            "Pane layouts\u{2026}".to_string(),
            self.config.tgz_layouts.is_empty(),
            SidebarContextAction::ShowPaneLayouts,
        ));
        // Everything else that can be started, which a right click on "+"
        // used to open directly.
        rows.push(SidebarDropdownRow {
            label: "Launcher\u{2026}".to_string(),
            dot_color: None,
            checkbox: None,
            divider_above: true,
            indent: false,
            trailing_chevron: false,
            trailing_hint: None,
            widget: None,
            inert: false,
            item_type: UIItemType::SidebarContextMenuItem {
                action: SidebarContextAction::ShowLauncher,
            },
        });

        self.paint_sidebar_dropdown(
            layers,
            menu.x as f32,
            menu.y as f32,
            AGENT_LAUNCH_MENU_W,
            false,
            &rows,
            None,
            None,
            0,
        )
    }

    /// Right-click submenu on a tab's × (close) button. Three entries:
    /// close the tabs above (sidebar) / to the left (tab bar), below / to the
    /// right, or all others. The clicked tab is always preserved.
    pub fn paint_close_tab_menu(
        &mut self,
        layers: &mut TripleLayerQuadAllocator,
    ) -> anyhow::Result<()> {
        let Some(menu) = self.close_tab_menu.clone() else {
            return Ok(());
        };
        if !self.config.tab_close_context_menu {
            self.close_tab_menu = None;
            return Ok(());
        }

        let (above_label, below_label) = match menu.source {
            CloseTabSource::Sidebar => ("Close Tabs Above", "Close Tabs Below"),
            CloseTabSource::TabBar => ("Close Tabs to the Left", "Close Tabs to the Right"),
        };

        let rows: Vec<SidebarDropdownRow> = vec![
            SidebarDropdownRow {
                label: above_label.to_string(),
                dot_color: None,
                checkbox: None,
                divider_above: false,
                indent: false,
                trailing_chevron: false,
                trailing_hint: None,
                widget: None,
                inert: false,
                item_type: UIItemType::CloseTabMenuItem {
                    source: menu.source,
                    action: CloseTabMenuAction::CloseAbove,
                },
            },
            SidebarDropdownRow {
                label: below_label.to_string(),
                dot_color: None,
                checkbox: None,
                divider_above: false,
                indent: false,
                trailing_chevron: false,
                trailing_hint: None,
                widget: None,
                inert: false,
                item_type: UIItemType::CloseTabMenuItem {
                    source: menu.source,
                    action: CloseTabMenuAction::CloseBelow,
                },
            },
            SidebarDropdownRow {
                label: "Close All Other Tabs".to_string(),
                dot_color: None,
                checkbox: None,
                divider_above: false,
                indent: false,
                trailing_chevron: false,
                trailing_hint: None,
                widget: None,
                inert: false,
                item_type: UIItemType::CloseTabMenuItem {
                    source: menu.source,
                    action: CloseTabMenuAction::CloseAllOther,
                },
            },
        ];

        // Tab-bar source anchors downward (× sits at the top of the window);
        // sidebar source anchors upward (× sits in the vertical list near
        // other buttons at the bottom of the sidebar column).
        let downward = matches!(menu.source, CloseTabSource::TabBar);

        // Size the panel to the longest row label rather than the fixed
        // agent-launch width: cell width and the boxy sentence labels ("Close
        // Tabs to the Right") need ~24 columns, which `AGENT_LAUNCH_MENU_W`
        // clips to ~16 and drops the final word. Work in pre-DPI logical
        // pixels to match the `paint_sidebar_dropdown` `width` parameter.
        let dpi_scale = (self.dimensions.dpi as f32 / 96.).clamp(1., 2.5);
        let cell_w_logical = self.render_metrics.cell_size.width as f32 / dpi_scale;
        let longest_cols = [above_label, below_label, "Close All Other Tabs"]
            .iter()
            .map(|s| unicode_column_width(s, None))
            .max()
            .unwrap_or(0) as f32;
        // Two `row_text_inset` gutters (12 logical px each, scaled to device
        // pixels to match `paint_sidebar_dropdown`'s internal `dpi_scale`)
        // plus a one-cell loose margin for rounding.
        let needed_w =
            longest_cols * cell_w_logical + 2. * 12. * dpi_scale + cell_w_logical * dpi_scale;
        let menu_w = needed_w.max(CLOSE_TAB_MENU_MIN_W);

        self.paint_sidebar_dropdown(
            layers,
            menu.x as f32,
            menu.y as f32,
            menu_w,
            downward,
            &rows,
            None,
            None,
            0,
        )
    }

    /// The right-click menu of a sidebar tab row or of the Agents header.
    /// Right-click on the fork's chrome always means "this object's options",
    /// so everything such a click used to do directly is a row here instead.
    pub fn paint_sidebar_context_menu(
        &mut self,
        layers: &mut TripleLayerQuadAllocator,
    ) -> anyhow::Result<()> {
        let Some(menu) = self.sidebar_context_menu.clone() else {
            return Ok(());
        };
        let tab_count = Mux::get()
            .get_window(self.mux_window_id)
            .map_or(0, |window| window.count_tabs());
        let (all_projects, collapsed) = {
            let state = self.agent_herd_state.borrow();
            (
                state.view == crate::agent_herd::HerdView::AllGrouped,
                state.collapsed,
            )
        };
        let row = |action| SidebarContextRow {
            action,
            label: "",
            divider_above: false,
            checkbox: None,
            opens_submenu: false,
        };
        let mut specs: Vec<(String, SidebarContextRow)> =
            sidebar_context_menu_rows(menu.kind, tab_count, all_projects, collapsed)
                .into_iter()
                .map(|spec| (spec.label.to_string(), spec))
                .collect();
        if let SidebarContextMenuKind::Tab { tab_idx } = menu.kind {
            // Above the closing rows, under a divider of their own.
            let mut extra: Vec<(String, SidebarContextAction)> = Vec::new();
            let (ports, pr) = self.tab_ports_and_pr(tab_idx);
            for port in ports
                .iter()
                .take(crate::termwindow::tgz_tab_status::MAX_PORTS_SHOWN)
            {
                extra.push((
                    format!("Open localhost:{port}"),
                    SidebarContextAction::OpenPort(*port),
                ));
            }
            if let Some(pr) = pr {
                extra.push((
                    format!("Open pull request #{}", pr.number),
                    SidebarContextAction::OpenPullRequest,
                ));
            }
            if self.tab_worktree_top(tab_idx).is_some() {
                extra.push((
                    "Remove worktree\u{2026}".to_string(),
                    SidebarContextAction::RemoveWorktree,
                ));
            }
            let at = specs
                .iter()
                .position(|(_, spec)| spec.action == SidebarContextAction::CloseTab)
                .unwrap_or(specs.len());
            for (i, (label, action)) in extra.into_iter().enumerate() {
                specs.insert(
                    at + i,
                    (
                        label,
                        SidebarContextRow {
                            divider_above: i == 0,
                            ..row(action)
                        },
                    ),
                );
            }
        }
        if menu.kind == SidebarContextMenuKind::FooterAdd {
            specs.extend(
                self.sidebar_footer_addable()
                    .into_iter()
                    .map(|(item, label)| (label, row(SidebarContextAction::AddFooterItem(item)))),
            );
            specs.push((
                "Custom button\u{2026}".to_string(),
                SidebarContextRow {
                    divider_above: !specs.is_empty(),
                    ..row(SidebarContextAction::NewCustomButton)
                },
            ));
        }
        let grouping_on = self.config.sidebar_tab_grouping != config::SidebarTabGrouping::Off;
        match menu.kind {
            SidebarContextMenuKind::Tab { .. } if grouping_on && !specs.is_empty() => {
                // After Copy and the navigator, before the closing rows.
                let at = specs.len().min(2);
                specs.insert(
                    at,
                    (
                        "Move to group".to_string(),
                        SidebarContextRow {
                            opens_submenu: true,
                            ..row(SidebarContextAction::MoveToGroupMenu)
                        },
                    ),
                );
            }
            SidebarContextMenuKind::Sidebar if grouping_on => {
                specs.insert(
                    0,
                    (
                        "New group\u{2026}".to_string(),
                        row(SidebarContextAction::NewGroup),
                    ),
                );
            }
            SidebarContextMenuKind::MoveToGroup { tab_idx } if grouping_on => {
                let groups = self.tab_groups.borrow();
                let current = self
                    .mux_tab_ids()
                    .get(tab_idx)
                    .and_then(|tab| groups.group_of(*tab).cloned());
                for (idx, group) in groups.groups().iter().enumerate() {
                    if Some(&group.id) != current.as_ref() {
                        specs.push((
                            groups.display_name(&group.id),
                            row(SidebarContextAction::MoveToGroup(idx)),
                        ));
                    }
                }
                specs.push((
                    "New group\u{2026}".to_string(),
                    SidebarContextRow {
                        divider_above: !specs.is_empty(),
                        ..row(SidebarContextAction::NewGroup)
                    },
                ));
            }
            SidebarContextMenuKind::Group { group_idx } if grouping_on => {
                let (can_delete, has_tabs) = {
                    let groups = self.tab_groups.borrow();
                    match groups.groups().get(group_idx) {
                        Some(group) => (
                            groups.can_delete(&group.id),
                            !groups.tabs_of(&group.id, &self.mux_tab_ids()).is_empty(),
                        ),
                        None => (false, false),
                    }
                };
                specs.push((
                    "Rename group\u{2026}".to_string(),
                    row(SidebarContextAction::RenameGroup),
                ));
                specs.push((
                    "Group colour\u{2026}".to_string(),
                    row(SidebarContextAction::GroupColor),
                ));
                specs.push((
                    "New group\u{2026}".to_string(),
                    row(SidebarContextAction::NewGroup),
                ));
                specs.push((
                    "Regroup by folder".to_string(),
                    row(SidebarContextAction::RegroupByFolder),
                ));
                specs.push((
                    "Close tabs in group".to_string(),
                    SidebarContextRow {
                        divider_above: true,
                        ..row(SidebarContextAction::CloseGroupTabs)
                    },
                ));
                if can_delete {
                    // Same as the header's ×: the tabs stay, in the group above.
                    specs.push((
                        "Delete group".to_string(),
                        row(SidebarContextAction::DeleteGroup),
                    ));
                    if has_tabs {
                        specs.push((
                            "Delete group and its tabs".to_string(),
                            row(SidebarContextAction::DeleteGroupWithTabs),
                        ));
                    }
                }
            }
            _ => {}
        }
        if menu.kind == SidebarContextMenuKind::PaneLayouts {
            // The user's own layouts open a tab of their own, so they come
            // last, under a divider of their own.
            for (idx, def) in self.config.tgz_layouts.iter().enumerate() {
                specs.push((
                    format!("New tab: {}", def.name),
                    SidebarContextRow {
                        divider_above: idx == 0,
                        ..row(SidebarContextAction::OpenUserPaneLayout(idx))
                    },
                ));
            }
        }
        if specs.is_empty() {
            self.sidebar_context_menu = None;
            return Ok(());
        }

        // The layout menu names the key bound to each row, the way the
        // macOS menu bar does.
        let hints: Vec<Option<String>> = specs
            .iter()
            .map(|(_, spec)| {
                if menu.kind != SidebarContextMenuKind::PaneLayouts {
                    return None;
                }
                use config::keyassignment::KeyAssignment;
                let action = match spec.action {
                    SidebarContextAction::BalancePanes => KeyAssignment::BalancePanes,
                    SidebarContextAction::ApplyPaneLayout(layout) => {
                        KeyAssignment::ApplyPaneLayout(layout)
                    }
                    SidebarContextAction::OpenUserPaneLayout(idx) => KeyAssignment::OpenPaneLayout(
                        self.config.tgz_layouts.get(idx)?.name.clone(),
                    ),
                    _ => return None,
                };
                self.shortcut_text(&action)
            })
            .collect();

        // Sized to the longest label, as the close-tab menu is.
        let dpi_scale = (self.dimensions.dpi as f32 / 96.).clamp(1., 2.5);
        let cell_w_logical = self.render_metrics.cell_size.width as f32 / dpi_scale;
        let longest_cols = specs
            .iter()
            .zip(&hints)
            .map(|((label, spec), hint)| {
                unicode_column_width(label, None)
                    + if spec.checkbox.is_some() { 3 } else { 0 }
                    + hint
                        .as_deref()
                        .map_or(0, |hint| unicode_column_width(hint, None) + 3)
            })
            .max()
            .unwrap_or(0) as f32;
        let needed_w =
            longest_cols * cell_w_logical + 2. * 12. * dpi_scale + cell_w_logical * dpi_scale;
        let menu_w = needed_w.max(AGENT_LAUNCH_MENU_W);

        let rows: Vec<SidebarDropdownRow> = specs
            .into_iter()
            .zip(hints)
            .map(|((label, spec), hint)| SidebarDropdownRow {
                label,
                dot_color: None,
                checkbox: spec.checkbox,
                divider_above: spec.divider_above,
                indent: false,
                trailing_chevron: spec.opens_submenu,
                trailing_hint: hint,
                widget: None,
                inert: false,
                item_type: UIItemType::SidebarContextMenuItem {
                    action: spec.action,
                },
            })
            .collect();

        // The Agents section sits right above the footer: its menu grows
        // upward, over the tab list, rather than down over the buttons.
        // So do the footer's own menus.
        let downward = !matches!(
            menu.kind,
            SidebarContextMenuKind::AgentSection
                | SidebarContextMenuKind::FooterAdd
                | SidebarContextMenuKind::FooterItem(_)
                | SidebarContextMenuKind::PaneLayouts
        );
        self.paint_sidebar_dropdown(
            layers,
            menu.x as f32,
            menu.y as f32,
            menu_w,
            downward,
            &rows,
            None,
            None,
            0,
        )
    }

    /// Sidebar SSH quick-launch dropdown. One row per pre-registered
    /// `SshDomain` whose transport is usable (installed binary for mosh/et).
    /// The usage popup: each subscription's rate-limit windows as bars
    /// (Claude, then Codex), OpenCode's spend, then the live sessions, today,
    /// the last week, and a bar per day. Rows come from `tgz_usage_menu`;
    /// every figure was read off this thread, so painting only locks and
    /// clones.
    pub fn paint_usage_menu(
        &mut self,
        layers: &mut TripleLayerQuadAllocator,
    ) -> anyhow::Result<()> {
        use crate::termwindow::tgz_usage_menu::{self, UsageRowAction};
        let Some(menu) = self.usage_menu.clone() else {
            // However it was closed, it opens again in its compact form.
            self.usage_graph_expanded = false;
            return Ok(());
        };
        let history = tgz_usage_menu::history_for_menu();
        let (sessions, claude_active, without_figures) = {
            let herd = self.agent_herd_state.borrow();
            let sessions: Vec<tgz_usage_menu::LiveSession> = herd
                .agents
                .iter()
                .filter_map(|agent| {
                    Some(tgz_usage_menu::LiveSession {
                        name: agent.name.clone(),
                        tokens: herd_agent_tokens(agent)?,
                        cost: agent.cost.clone(),
                    })
                })
                .collect();
            let claude_active = herd
                .agents
                .iter()
                .any(|agent| agent.vendor == crate::agent_herd::vendor::AgentVendor::Claude);
            let active: Vec<AgentVendor> = herd
                .agents
                .iter()
                .map(|agent| agent.vendor.clone())
                .collect();
            let with_tokens: Vec<AgentVendor> = herd
                .agents
                .iter()
                .filter(|agent| herd_agent_tokens(agent).is_some())
                .map(|agent| agent.vendor.clone())
                .collect();
            let without_figures =
                tgz_usage_menu::vendors_without_figures(&active, &with_tokens, history.as_deref());
            (sessions, claude_active, without_figures)
        };
        let now = std::time::SystemTime::now();
        let cols = if self.usage_graph_expanded {
            tgz_usage_menu::USAGE_MENU_WIDE_COLS
        } else {
            tgz_usage_menu::USAGE_MENU_COLS
        };
        let hovered_day = match self.last_ui_item.as_ref().map(|item| &item.item_type) {
            Some(UIItemType::SidebarUsageMenuRow {
                action: UsageRowAction::ChartDay(index),
            }) => Some(*index),
            _ => None,
        };
        let mut usage_rows = vec![];
        if self.config.agent_ui.section.show_quota {
            let snapshot = crate::agent_herd::quota::snapshot();
            usage_rows = tgz_usage_menu::quota_rows(&tgz_usage_menu::QuotaInputs {
                snapshot: &snapshot,
                relay: crate::termwindow::tgz_usage_relay::last_status(),
                claude_active,
                without_figures,
                opencode: history.as_deref().and_then(|history| history.opencode),
                now,
            });
        }
        let mut token_rows = tgz_usage_menu::usage_rows(
            &sessions,
            history.as_deref(),
            chrono::Local::now().date_naive(),
            tgz_usage_menu::GraphView {
                days: self.usage_graph_days,
                expanded: self.usage_graph_expanded,
                hovered: hovered_day,
            },
        );
        if let Some(first) = token_rows.first_mut() {
            first.divider_above = !usage_rows.is_empty();
        }
        usage_rows.extend(token_rows);

        let rows: Vec<SidebarDropdownRow> = usage_rows
            .into_iter()
            .map(|row| SidebarDropdownRow {
                // A vendor's colour is named by the chart's legend; a dot
                // before its card would only decorate.
                dot_color: None,
                checkbox: None,
                divider_above: row.divider_above,
                indent: row.indent,
                trailing_chevron: row.trailing_chevron,
                trailing_hint: None,
                widget: row.line(),
                inert: row.action == UsageRowAction::Inert,
                item_type: UIItemType::SidebarUsageMenuRow { action: row.action },
                label: row.label,
            })
            .collect();

        // In pre-DPI logical pixels, like `paint_sidebar_dropdown`'s `width`.
        let dpi_scale = (self.dimensions.dpi as f32 / 96.).clamp(1., 2.5);
        let cell_w_logical = self.render_metrics.cell_size.width as f32 / dpi_scale;
        let menu_w = cols as f32 * cell_w_logical + SSH_MENU_TEXT_MARGIN;
        self.paint_sidebar_dropdown(
            layers,
            menu.x as f32,
            menu.y as f32,
            menu_w,
            false,
            &rows,
            None,
            None,
            0,
        )?;

        // Repaints are on demand: without a deadline the reset countdowns and
        // "updated 2m ago" would only move when the mouse does. Once a minute,
        // on the minute, and only while the popup is open.
        let into_minute = now
            .duration_since(std::time::SystemTime::UNIX_EPOCH)
            .map(|since| since.as_millis() % 60_000)
            .unwrap_or(0) as u64;
        let next_minute = Instant::now() + Duration::from_millis(60_000 - into_minute + 50);
        let mut animation = self.has_animation.borrow_mut();
        if animation.map_or(true, |at| at > next_minute) {
            *animation = Some(next_minute);
        }
        Ok(())
    }

    /// One day of a usage graph, standing on the bottom of `area`: each
    /// vendor's share stacked in `day_vendors` order, as tall against `area` as
    /// the day is against `max`. An empty day keeps a one-pixel stub, so the
    /// graph still shows how many days it covers.
    fn paint_usage_bar(
        &self,
        layers: &mut TripleLayerQuadAllocator,
        area: RectF,
        day: crate::agent_herd::usage_history::DayTokens,
        max: u64,
        track_bg: LinearRgba,
        highlight: bool,
    ) -> anyhow::Result<()> {
        let sb = self.sidebar_palette();
        let dpi_scale = (self.dimensions.dpi as f32 / 96.).clamp(1., 2.5);
        let (x, w, bottom) = (area.min_x(), area.width(), area.max_y());
        let total = day.total();
        if total == 0 || max == 0 {
            let stub = dpi_scale.max(1.);
            self.filled_rectangle(
                layers,
                2,
                euclid::rect(x, bottom - stub, w, stub),
                lerp_rgba(track_bg, sb.text_active, USAGE_GAUGE_TRACK_MIX),
            )?;
            return Ok(());
        }
        let height = (area.height() * (total as f32 / max as f32).min(1.)).max(2. * dpi_scale);
        let lift = |color: LinearRgba| {
            if highlight {
                lerp_rgba(color, sb.text_active, 0.3)
            } else {
                color
            }
        };
        let mut top = bottom;
        for (vendor, tokens) in crate::termwindow::tgz_usage_menu::day_vendors(&day) {
            if tokens == 0 {
                continue;
            }
            let share = height * tokens as f32 / total as f32;
            top -= share;
            self.filled_rectangle(
                layers,
                2,
                euclid::rect(x, top, w, share),
                lift(srgb8_to_linear_tuple(vendor.dot_color())),
            )?;
        }
        Ok(())
    }

    /// Clicking a row spawns the connection into a new tab — `WezTerm`/`Ssh`
    /// through the mux domain, `Mosh`/`Et` as a plain shell command. There is
    /// no expandable submenu: every row is a single click, mirroring the
    /// new-tab dropdown's flat list.
    pub fn paint_ssh_launch_menu(
        &mut self,
        layers: &mut TripleLayerQuadAllocator,
    ) -> anyhow::Result<()> {
        let Some(menu) = self.ssh_launch_menu.clone() else {
            return Ok(());
        };
        let entries = self.ssh_quick_launch_entries();
        if entries.is_empty() {
            self.ssh_launch_menu = None;
            return Ok(());
        }

        use crate::termwindow::tgz_ssh_hosts;
        let matching = tgz_ssh_hosts::filter_entries(&entries, &menu.query);

        // Wide enough for the longest host row, from the whole list rather
        // than the filtered one so the panel does not resize while typing.
        // In pre-DPI logical pixels, like `paint_sidebar_dropdown`'s `width`.
        let dpi_scale = (self.dimensions.dpi as f32 / 96.).clamp(1., 2.5);
        let cell_w_logical = self.render_metrics.cell_size.width as f32 / dpi_scale;
        let menu_w = ((tgz_ssh_hosts::widest_row_cols(&entries) + SSH_MENU_SPARE_COLS) as f32
            * cell_w_logical
            + SSH_MENU_TEXT_MARGIN)
            .clamp(AGENT_LAUNCH_MENU_W, SSH_MENU_MAX_W);
        let text_cols = ((menu_w - SSH_MENU_TEXT_MARGIN) / cell_w_logical).floor() as usize;
        let ssh_row = |label: String, domain_name: &str, divider_above: bool| SidebarDropdownRow {
            label,
            dot_color: None,
            checkbox: None,
            divider_above,
            indent: false,
            trailing_chevron: false,
            trailing_hint: None,
            widget: None,
            // A row without a host (the search row, "No hosts match") is
            // not a button: no hover fill, and a click on it does nothing
            // (see `mouse_event_sidebar_ssh_menu_item`).
            inert: domain_name.is_empty(),
            item_type: UIItemType::SidebarSshMenuItem {
                domain_name: domain_name.to_string(),
            },
        };

        let mut rows: Vec<SidebarDropdownRow> = Vec::with_capacity(matching.len() + 2);
        // The search row leads the menu and stays put while the hosts scroll
        // under it (`sticky_rows` below).
        rows.push(ssh_row(
            tgz_ssh_hosts::search_row_label(&menu.query, menu.search_active, text_cols),
            "",
            false,
        ));
        if matching.is_empty() {
            rows.push(ssh_row(tgz_ssh_hosts::NO_MATCH_ROW.to_string(), "", true));
        }
        let mut previous_recent = None;
        for entry in matching {
            // One divider under the search row, and one where the recent
            // hosts end and the rest begin.
            let divider_above = match previous_recent {
                None => true,
                Some(was_recent) => was_recent && !entry.recent,
            };
            previous_recent = Some(entry.recent);
            rows.push(ssh_row(
                tgz_ssh_hosts::entry_row_label(entry),
                &entry.domain_name,
                divider_above,
            ));
        }
        // Last, under its own divider: set up another host.
        rows.push(SidebarDropdownRow {
            label: "+ New connection\u{2026}".to_string(),
            dot_color: None,
            checkbox: None,
            divider_above: true,
            indent: false,
            trailing_chevron: false,
            trailing_hint: None,
            widget: None,
            inert: false,
            item_type: UIItemType::SidebarSshNewConnection,
        });

        // The button anchors at the bottom of the sidebar, so the dropdown
        // grows upward — same as the agent launch menu.
        self.paint_sidebar_dropdown(
            layers,
            menu.x as f32,
            menu.y as f32,
            menu_w,
            false,
            &rows,
            Some(menu.scroll_offset),
            None,
            1,
        )
    }

    /// Shared renderer for the sidebar's small anchored dropdowns.
    ///
    /// Rows may carry an adapter-colored dot, a checkbox, or neither, and may
    /// request a divider above them. Geometry matches `paint_pane_copy_menu`
    /// so all three menus look identical.
    ///
    /// `downward` controls which side of the anchor the menu opens toward.
    /// Sidebar buttons near the bottom of the window pass `false` so the menu
    /// opens upward; tab-bar close buttons near the top pass `true` so the
    /// menu opens downward.
    ///
    /// `scroll` opts a menu into scrolling: `Some(offset)` caps the panel at
    /// `DROPDOWN_MAX_VISIBLE_ROWS` (or the window, whichever is shorter), paints
    /// the rows from `offset`, and adds a scroll thumb once they overflow. The
    /// geometry lands in `sidebar_dropdown_scroll` for the mouse handlers.
    /// `None` paints every row, as a menu that never scrolls always has.
    ///
    /// The first `sticky_rows` rows are a head that does not scroll (a search
    /// row): they are painted on a sunken field, the rest scrolls under them,
    /// and the scroll offset counts rows after the head.
    pub(crate) fn paint_sidebar_dropdown(
        &mut self,
        layers: &mut TripleLayerQuadAllocator,
        anchor_x: f32,
        anchor_y: f32,
        width: f32,
        downward: bool,
        rows: &[SidebarDropdownRow],
        scroll: Option<usize>,
        pin: Option<&mut DropdownPin>,
        sticky_rows: usize,
    ) -> anyhow::Result<()> {
        if scroll.is_some() {
            // Recomputed below; a menu that no longer overflows must not keep
            // the thumb of an earlier paint.
            self.sidebar_dropdown_scroll = None;
        }
        if rows.is_empty() {
            return Ok(());
        }

        let cell_width = self.render_metrics.cell_size.width;
        let cell_height = self.render_metrics.cell_size.height;
        let cell_h_f = cell_height as f32;
        let dpi_scale = (self.dimensions.dpi as f32 / 96.).clamp(1., 2.5);
        let row_vpad = 6. * dpi_scale;
        let row_h = (cell_h_f + 2. * row_vpad).max(PANE_COPY_MENU_ROW_H * dpi_scale);
        let menu_pad = 8. * dpi_scale;
        let row_radius = (MENU_ROW_RADIUS * dpi_scale).min(row_h * 0.5);
        let row_inset = 4. * dpi_scale;
        let row_text_inset = 12. * dpi_scale;
        let divider_h = (1. * dpi_scale).max(1.);
        let divider_gap = 4. * dpi_scale;
        let divider_band = divider_gap * 2. + divider_h;
        // Never wider than the window itself; a 420px submenu on a narrow
        // window would otherwise be clamped to a negative x below.
        let menu_w = (width * dpi_scale)
            .min(self.dimensions.pixel_width as f32 - FLOAT_GAP * 2.)
            .max(AGENT_LAUNCH_MENU_W);
        let row_heights: Vec<f32> = rows
            .iter()
            .map(|row| {
                row_h * dropdown_row_height_rows(row) as f32
                    + if row.divider_above { divider_band } else { 0. }
            })
            .collect();
        let window_h = self.dimensions.pixel_height as f32;
        // Room for the capped number of rows *and* a divider: a divider in
        // view would otherwise push the last row out and leave a blank strip
        // in its place.
        let divider_room = if rows.iter().any(|row| row.divider_above) {
            divider_band
        } else {
            0.
        };
        let cap_body = (DROPDOWN_MAX_VISIBLE_ROWS as f32 * row_h + divider_room)
            .min(window_h - FLOAT_GAP * 2. - menu_pad)
            .max(row_h);
        // A pinned menu decides its side once, from the height it will grow
        // to, and then only ever grows downward from that edge, scrolling
        // whatever does not fit above the window's bottom.
        let pinned_top = pin.map(|pin| {
            let top = pin.top.unwrap_or_else(|| {
                let expected_h =
                    (pin.expected_rows as f32 * row_h + divider_band).min(cap_body) + menu_pad;
                dropdown_top(anchor_y, expected_h, downward, window_h)
            });
            // The window may have shrunk since the first paint.
            let top = top.clamp(
                FLOAT_GAP,
                (window_h - FLOAT_GAP - menu_pad - row_h).max(FLOAT_GAP),
            );
            pin.top = Some(top);
            top
        });
        // A menu that opened above its button keeps its *bottom* edge at
        // the button and grows upward. Pinning its top instead left a
        // two-row "Scanning…" panel floating as high as the full list
        // would reach, far from the button that opened it.
        let opens_above = pinned_top.is_some_and(|top| top < anchor_y);
        let max_body = match pinned_top {
            Some(_) if opens_above => cap_body
                .min(anchor_y - FLOAT_GAP * 2. - menu_pad)
                .max(row_h),
            Some(top) => cap_body
                .min(window_h - top - FLOAT_GAP - menu_pad)
                .max(row_h),
            None => cap_body,
        };
        let sticky_rows = sticky_rows.min(rows.len());
        let sticky_h: f32 = row_heights[..sticky_rows].iter().sum();
        // What is left for the rows that scroll, once the head has its share.
        let scroll_body = (max_body - sticky_h).max(row_h);
        let viewport = scroll
            .and_then(|offset| dropdown_viewport(&row_heights[sticky_rows..], offset, scroll_body));
        // A scrolling panel keeps one fixed height, so it neither jitters as a
        // divider scrolls in and out nor flips sides mid-scroll.
        let menu_h = match viewport {
            Some(_) => sticky_h + scroll_body + menu_pad,
            None => row_heights.iter().sum::<f32>() + menu_pad,
        };
        // Indices into `rows`; the viewport's own count from after the head.
        let (view_first, view_end) = viewport.map_or((sticky_rows, rows.len()), |v| {
            (sticky_rows + v.first, sticky_rows + v.end)
        });
        let scrollbar_w = SIDEBAR_SCROLLBAR_W * 0.6 * dpi_scale;
        let scrollbar_gutter = if viewport.is_some() {
            scrollbar_w + DROPDOWN_SCROLLBAR_INSET * dpi_scale
        } else {
            0.
        };
        // Rows stop short of the gutter so the thumb never sits on a label.
        let rows_w = menu_w - scrollbar_gutter;

        let max_x = (self.dimensions.pixel_width as f32 - menu_w - FLOAT_GAP).max(FLOAT_GAP);
        let menu_x = anchor_x.clamp(FLOAT_GAP, max_x);
        // Open in the requested direction; if that would run off-screen,
        // flip to the other side so the menu stays visible.
        let menu_y = match pinned_top {
            Some(_) if opens_above => (anchor_y - FLOAT_GAP - menu_h).max(FLOAT_GAP),
            Some(top) => top,
            None => dropdown_top(anchor_y, menu_h, downward, window_h),
        };

        let sb = self.sidebar_palette();
        let fg = sb.text_active;
        let bg = opaque(sb.row_fill);
        let hover_bg = opaque(sb.pressed_fill);
        let pressed_bg = opaque(lerp_rgba(bg, fg, 0.28));

        self.paint_menu_surface(
            layers,
            euclid::rect(menu_x, menu_y, menu_w, menu_h),
            bg,
            sb.menu_border,
        )?;

        let _palette = self.palette().clone();
        let gl_state = self.render_state.as_ref().unwrap();
        let _white_space = gl_state.util_sprites.white_space.texture_coords();
        let _filled_box = gl_state.util_sprites.filled_box.texture_coords();
        let render_text = |this: &mut Self,
                           layers: &mut TripleLayerQuadAllocator,
                           text: &str,
                           x: f32,
                           y: f32,
                           pixel_width: f32,
                           fg: LinearRgba,
                           default_bg: LinearRgba|
         -> anyhow::Result<()> {
            let _ = default_bg;
            this.paint_chrome_text(layers, text, x, y, pixel_width, fg, false)
        };

        // Behind the rows (hit-testing walks `ui_items` newest first), for
        // every dropdown: a wheel over the padding or a divider scrolls this
        // menu instead of falling through to what it covers, and a click
        // there neither dismisses it nor reaches the control underneath.
        self.ui_items.push(UIItem {
            x: menu_x.max(0.) as usize,
            y: menu_y.max(0.) as usize,
            width: menu_w as usize,
            height: menu_h.ceil() as usize,
            item_type: UIItemType::SidebarDropdownBody,
        });

        let hovered_item = self
            .last_ui_item
            .as_ref()
            .map(|item| item.item_type.clone());
        let left_pressed = self.current_mouse_buttons.contains(&MousePress::Left);
        let dot_size = (cell_h_f * 0.42).clamp(5., 10.);

        let box_size = (cell_h_f * 0.62).clamp(9., 16.);
        let mut row_y = menu_y + menu_pad * 0.5;

        if sticky_rows > 0 {
            // The head reads as a field to type into, not as a menu row.
            self.sidebar_rounded_fill(
                layers,
                1,
                euclid::rect(menu_x + row_inset, row_y, rows_w - row_inset * 2., sticky_h),
                row_radius,
                opaque(lerp_rgba(bg, fg, 0.10)),
            )?;
        }

        for row in rows[..sticky_rows]
            .iter()
            .chain(&rows[view_first..view_end])
        {
            if row.divider_above {
                let divider_y = row_y + divider_gap;
                self.filled_rectangle(
                    layers,
                    2,
                    euclid::rect(
                        menu_x + row_text_inset,
                        divider_y,
                        (rows_w - row_text_inset * 2.).max(1.),
                        divider_h,
                    ),
                    lerp_rgba(bg, fg, 0.20),
                )?;
                row_y = divider_y + divider_h + divider_gap;
            }

            let this_h = row_h * dropdown_row_height_rows(row) as f32;
            let item_type = row.item_type.clone();
            // The row the arrow keys are on is drawn as the hovered one, and
            // ringed so it reads as the keyboard's.
            let key_selected =
                !row.inert && self.dropdown_key_selected.as_ref() == Some(&item_type);
            let hovered = !row.inert && (hovered_item.as_ref() == Some(&item_type) || key_selected);
            if key_selected {
                let ring_in = 3. * dpi_scale;
                self.paint_focus_ring(
                    layers,
                    1,
                    euclid::rect(
                        menu_x + row_inset + ring_in,
                        row_y + ring_in,
                        (rows_w - row_inset * 2. - ring_in * 2.).max(1.),
                        (row_h * dropdown_row_height_rows(row) as f32 - ring_in * 2.).max(1.),
                    ),
                    (row_radius - ring_in).max(0.),
                    bg,
                )?;
            }
            let pressed =
                hovered && left_pressed && self.pressed_ui_item.as_ref() == Some(&item_type);
            let row_bg = if pressed {
                pressed_bg
            } else if hovered {
                hover_bg
            } else {
                bg
            };
            if hovered || pressed {
                self.sidebar_rounded_fill(
                    layers,
                    1,
                    euclid::rect(menu_x + row_inset, row_y, rows_w - row_inset * 2., this_h),
                    row_radius,
                    row_bg,
                )?;
            }

            // Leading marker: an adapter-colored dot, a checkbox, or nothing.
            let mut text_x = menu_x + row_text_inset;
            if row.indent {
                text_x += cell_width as f32;
            }
            if let Some(color) = row.dot_color {
                self.sidebar_rounded_fill(
                    layers,
                    2,
                    euclid::rect(text_x, row_y + (row_h - dot_size) * 0.5, dot_size, dot_size),
                    dot_size * 0.5,
                    color,
                )?;
                text_x += dot_size + ACTION_ICON_GAP;
            } else if let Some(checked) = row.checkbox {
                // Hand-drawn checkbox rather than a ☑ glyph, which is not
                // guaranteed to exist in the user's font.
                let box_y = row_y + (row_h - box_size) * 0.5;
                let box_radius = (2. * dpi_scale).min(box_size * 0.5);
                self.sidebar_rounded_fill(
                    layers,
                    2,
                    euclid::rect(text_x, box_y, box_size, box_size),
                    box_radius,
                    lerp_rgba(bg, fg, if hovered { 0.70 } else { 0.45 }),
                )?;
                if !checked {
                    // Punch the interior back out to leave an outline-only box.
                    let inset = (1.5 * dpi_scale).min(box_size * 0.4);
                    self.sidebar_rounded_fill(
                        layers,
                        2,
                        euclid::rect(
                            text_x + inset,
                            box_y + inset,
                            (box_size - inset * 2.).max(1.),
                            (box_size - inset * 2.).max(1.),
                        ),
                        (box_radius - inset * 0.5).max(0.),
                        row_bg,
                    )?;
                }
                text_x += box_size + ACTION_ICON_GAP;
            }

            let chevron_w = if row.trailing_chevron {
                cell_width as f32 + CHEVRON_GAP
            } else {
                0.
            };
            // A quota bar and its caption take a fixed band at the right, so
            // the bars of consecutive rows line up; the label gives way.
            let mut label_right = menu_x + rows_w - row_text_inset - chevron_w;
            // Hit areas a widget adds on top of its row (chart bars, span
            // buttons): pushed after the row's own, so they win hit-testing.
            let mut widget_items: Vec<UIItem> = vec![];
            let mut draw_label = true;
            use crate::termwindow::tgz_ui_text::{Align, UiFont};
            if let Some(hint) = row.trailing_hint.as_deref().filter(|h| !h.is_empty()) {
                let hint_w = self.ui_text_width(UiFont::Regular, hint);
                let text_y = row_y + (row_h - self.ui_line_height(UiFont::Regular)) * 0.5;
                self.paint_ui_text(
                    layers,
                    UiFont::Regular,
                    hint,
                    label_right - hint_w,
                    text_y,
                    hint_w,
                    sb.text_idle,
                    Align::Left,
                )?;
                label_right -= hint_w + 16. * dpi_scale;
            }
            use crate::termwindow::tgz_usage_menu::{RowWidget, CELL_COLUMN_TEMPLATES};
            let header = row.widget.as_ref().is_some_and(|line| line.header);
            // Value columns, laid right to left from the row's right edge.
            // Each is as wide as its template or its own text, whichever is
            // wider, so the figures of consecutive rows share a right edge.
            if let Some(line) = &row.widget {
                let col_gap = USAGE_CELL_GAP * dpi_scale;
                let font = if line.header {
                    UiFont::Small
                } else {
                    UiFont::Regular
                };
                let text_y = row_y + (row_h - self.ui_line_height(font)) * 0.5;
                let mut right = label_right;
                for (index, cell) in line.cells.iter().rev().enumerate() {
                    let min_w = CELL_COLUMN_TEMPLATES.get(index).map_or(0., |templates| {
                        templates
                            .iter()
                            .map(|template| self.ui_text_width(UiFont::Regular, template))
                            .fold(0., f32::max)
                    });
                    let col_w = self.ui_text_width(font, &cell.text).max(min_w);
                    let color = if cell.dim || line.header {
                        sb.text_idle
                    } else {
                        contrast_label_color(row_bg, sb.text_active)
                    };
                    self.paint_ui_text(
                        layers,
                        font,
                        &cell.text,
                        right - col_w,
                        text_y,
                        col_w,
                        color,
                        Align::Right,
                    )?;
                    right -= col_w + col_gap;
                }
                label_right = right;
            }
            match row.widget.as_ref().and_then(|line| line.widget.as_ref()) {
                None => {}
                Some(RowWidget::Gauge(gauge)) => {
                    use crate::termwindow::tgz_usage_menu::GAUGE_COLS;
                    let cell_w = cell_width as f32;
                    let bar_w = GAUGE_COLS as f32 * cell_w;
                    let bar_x = label_right - bar_w;
                    let bar_h = (cell_h_f * USAGE_GAUGE_HEIGHT_RATIO).max(3. * dpi_scale);
                    let bar_y = row_y + (row_h - bar_h) * 0.5;
                    if bar_x > text_x {
                        self.sidebar_pill_fill(
                            layers,
                            2,
                            euclid::rect(bar_x, bar_y, bar_w, bar_h),
                            bar_h * 0.5,
                            lerp_rgba(row_bg, fg, USAGE_GAUGE_TRACK_MIX),
                        )?;
                        let fraction = gauge.fraction.clamp(0., 1.);
                        if fraction > 0. {
                            // Never thinner than its own rounded ends, so 1% shows.
                            let fill_w = (bar_w * fraction).max(bar_h);
                            self.sidebar_pill_fill(
                                layers,
                                2,
                                euclid::rect(bar_x, bar_y, fill_w, bar_h),
                                bar_h * 0.5,
                                sb.gauge_color(gauge.level),
                            )?;
                        }
                        label_right = bar_x - USAGE_GAUGE_GAP * dpi_scale;
                    }
                }
                Some(RowWidget::Bars(bars)) => {
                    use crate::agent_herd::usage_history::DayTokens;
                    use crate::termwindow::tgz_usage_menu::{bar_slots, GRAPH_BAR_COLS};
                    let cell_w = cell_width as f32;
                    let strip_w = (GRAPH_BAR_COLS as f32 * cell_w).min(label_right - text_x);
                    let strip_h = (cell_h_f * USAGE_BARS_HEIGHT_RATIO).max(4. * dpi_scale);
                    let base_y = row_y + (row_h + strip_h) * 0.5;
                    let max = bars.days.iter().map(DayTokens::total).max().unwrap_or(0);
                    let slots = bar_slots(
                        bars.days.len(),
                        strip_w,
                        USAGE_BAR_GAP * dpi_scale,
                        cell_w * 0.8,
                    );
                    // Flush left, under where a label would start.
                    let shift = slots.first().map_or(0., |(x, _)| *x);
                    for ((x, w), day) in slots.iter().zip(&bars.days) {
                        self.paint_usage_bar(
                            layers,
                            euclid::rect(text_x + x - shift, base_y - strip_h, *w, strip_h),
                            *day,
                            max,
                            row_bg,
                            false,
                        )?;
                    }
                }
                Some(RowWidget::Chart(chart)) => {
                    use crate::termwindow::tgz_usage_menu::{bar_slots, UsageRowAction};
                    draw_label = false;
                    let cell_w = cell_width as f32;
                    let left = menu_x + row_text_inset;
                    let right = menu_x + rows_w - row_text_inset;
                    let tick_w = chart
                        .ticks
                        .iter()
                        .map(|(_, text)| self.ui_text_width(UiFont::Regular, text))
                        .fold(cell_w, f32::max);
                    let plot_x = left + tick_w + cell_w;
                    let plot_w = (right - plot_x).max(1.);
                    // A line for the legend above the plot, one for the dates
                    // below it.
                    let plot_top = row_y + cell_h_f * 1.5;
                    let label_band = cell_h_f + 4. * dpi_scale;
                    let plot_bottom = row_y + this_h - label_band;
                    let plot_h = (plot_bottom - plot_top).max(1.);

                    // Every vendor with a token in the span, in the order the
                    // bars stack them, each as a swatch of its bar colour.
                    let mut legend_x = plot_x;
                    let empty = crate::agent_herd::usage_history::DayTokens::default();
                    let stacked = crate::termwindow::tgz_usage_menu::day_vendors(&empty);
                    for (vendor, _) in stacked {
                        let used = chart.days.iter().any(|day| {
                            crate::termwindow::tgz_usage_menu::day_vendors(day)
                                .iter()
                                .any(|(seen, tokens)| *seen == vendor && *tokens > 0)
                        });
                        if !used {
                            continue;
                        }
                        self.sidebar_rounded_fill(
                            layers,
                            2,
                            euclid::rect(
                                legend_x,
                                row_y + (cell_h_f - dot_size) * 0.5,
                                dot_size,
                                dot_size,
                            ),
                            (2. * dpi_scale).min(dot_size * 0.5),
                            srgb8_to_linear_tuple(vendor.dot_color()),
                        )?;
                        legend_x += dot_size + ACTION_ICON_GAP;
                        let name = vendor.label().to_string();
                        let name_w = self.ui_text_width(UiFont::Regular, &name);
                        render_text(
                            self,
                            layers,
                            &name,
                            legend_x,
                            row_y,
                            name_w,
                            sb.text_idle,
                            bg,
                        )?;
                        legend_x += name_w + cell_w * 2.;
                    }

                    for (value, text) in &chart.ticks {
                        let fraction = if chart.axis_max == 0 {
                            0.
                        } else {
                            *value as f32 / chart.axis_max as f32
                        };
                        let y = plot_bottom - plot_h * fraction;
                        self.filled_rectangle(
                            layers,
                            2,
                            euclid::rect(plot_x, y, plot_w, divider_h),
                            lerp_rgba(bg, fg, USAGE_CHART_GRID_MIX),
                        )?;
                        self.paint_ui_text(
                            layers,
                            UiFont::Regular,
                            text,
                            left,
                            y - self.ui_line_height(UiFont::Regular) * 0.5,
                            tick_w,
                            sb.text_idle,
                            Align::Right,
                        )?;
                    }

                    // Every day gets an equal share of the plot's width, its
                    // bar about three fifths of it, so a week spreads across
                    // the chart instead of bunching up in its middle.
                    let share = plot_w / chart.days.len().max(1) as f32;
                    let gap = (share * USAGE_CHART_GAP_SHARE).max(USAGE_CHART_BAR_GAP * dpi_scale);
                    let slots = bar_slots(chart.days.len(), plot_w, gap, share);
                    for (index, ((x, w), day)) in slots.iter().zip(&chart.days).enumerate() {
                        let x = plot_x + x;
                        let hovered_bar = chart.hovered == Some(index);
                        if hovered_bar {
                            // The whole column, so the hovered day reads even
                            // when its bar is short.
                            self.sidebar_rounded_fill(
                                layers,
                                1,
                                euclid::rect(x - gap * 0.5, plot_top, w + gap, plot_h),
                                row_radius.min((w + gap) * 0.5),
                                lerp_rgba(bg, fg, USAGE_CHART_GRID_MIX),
                            )?;
                        }
                        self.paint_usage_bar(
                            layers,
                            euclid::rect(x, plot_top, *w, plot_h),
                            *day,
                            chart.axis_max,
                            bg,
                            hovered_bar,
                        )?;
                        widget_items.push(UIItem {
                            x: (x - gap * 0.5).max(0.) as usize,
                            y: plot_top as usize,
                            width: (w + gap).ceil() as usize,
                            height: (plot_h + label_band).ceil() as usize,
                            item_type: UIItemType::SidebarUsageMenuRow {
                                action: UsageRowAction::ChartDay(index),
                            },
                        });
                    }

                    let last = chart.days.len().saturating_sub(1);
                    for (index, text) in &chart.x_labels {
                        let Some((x, w)) = slots.get(*index) else {
                            continue;
                        };
                        let text_w = self.ui_text_width(UiFont::Regular, text);
                        let centre = plot_x + x + w * 0.5;
                        let label_x =
                            (centre - text_w * 0.5).clamp(left, (right - text_w).max(left));
                        let color = if chart.hovered == Some(*index) || *index == last {
                            sb.text_active
                        } else {
                            sb.text_idle
                        };
                        render_text(
                            self,
                            layers,
                            text,
                            label_x,
                            plot_bottom + 4. * dpi_scale,
                            text_w,
                            color,
                            bg,
                        )?;
                    }
                }
                Some(RowWidget::Tabs(tabs)) => {
                    let cell_w = cell_width as f32;
                    let pad_x = cell_w * 0.6;
                    let gap = 4. * dpi_scale;
                    let tab_h = (cell_h_f + 6. * dpi_scale).min(row_h);
                    let tab_y = row_y + (row_h - tab_h) * 0.5;
                    let mut x = menu_x + rows_w - row_text_inset;
                    for tab in tabs.iter().rev() {
                        let text_w = tab.label.chars().count() as f32 * cell_w;
                        let w = text_w + pad_x * 2.;
                        x -= w;
                        let tab_type = UIItemType::SidebarUsageMenuRow { action: tab.action };
                        let tab_hovered = hovered_item.as_ref() == Some(&tab_type);
                        let tab_pressed = tab_hovered
                            && left_pressed
                            && self.pressed_ui_item.as_ref() == Some(&tab_type);
                        let fill = if tab_pressed {
                            pressed_bg
                        } else if tab.active {
                            lerp_rgba(bg, sb.accent(), USAGE_TAB_ACTIVE_MIX)
                        } else if tab_hovered {
                            hover_bg
                        } else {
                            lerp_rgba(bg, fg, USAGE_CHART_GRID_MIX)
                        };
                        // Layer 1, same as the glyphs `render_text` emits
                        // next: a layer-2 fill paints over its own label.
                        self.sidebar_rounded_fill(
                            layers,
                            1,
                            euclid::rect(x, tab_y, w, tab_h),
                            row_radius.min(tab_h * 0.5),
                            fill,
                        )?;
                        render_text(
                            self,
                            layers,
                            &tab.label,
                            x + pad_x,
                            row_y + (row_h - cell_h_f) * 0.5,
                            text_w,
                            if tab.active || tab_hovered {
                                contrast_label_color(fill, sb.text_active)
                            } else {
                                sb.text_idle
                            },
                            fill,
                        )?;
                        widget_items.push(UIItem {
                            x: x as usize,
                            y: tab_y as usize,
                            width: w.ceil() as usize,
                            height: tab_h.ceil() as usize,
                            item_type: tab_type,
                        });
                        x -= gap;
                    }
                    label_right = x - gap;
                }
            }
            if draw_label && header {
                self.paint_ui_text(
                    layers,
                    UiFont::Medium,
                    &row.label,
                    text_x,
                    row_y + (row_h - self.ui_line_height(UiFont::Medium)) * 0.5,
                    (label_right - text_x).max(1.),
                    contrast_label_color(row_bg, sb.text_active),
                    Align::Left,
                )?;
            } else if draw_label {
                render_text(
                    self,
                    layers,
                    &row.label,
                    text_x,
                    row_y + (row_h - cell_h_f) * 0.5,
                    (label_right - text_x).max(1.),
                    contrast_label_color(row_bg, sb.text_active),
                    row_bg,
                )?;
            }
            if row.trailing_chevron {
                render_text(
                    self,
                    layers,
                    "›",
                    menu_x + rows_w - row_text_inset - cell_width as f32,
                    row_y + (row_h - cell_h_f) * 0.5,
                    cell_width as f32,
                    contrast_label_color(row_bg, sb.text_active),
                    row_bg,
                )?;
            }
            let hit = UIItem {
                x: (menu_x + row_inset) as usize,
                y: row_y as usize,
                width: (rows_w - row_inset * 2.) as usize,
                height: this_h.ceil() as usize,
                item_type,
            };
            if !row.inert {
                self.dropdown_key_rows.push(hit.clone());
            }
            self.ui_items.push(hit);
            self.ui_items.extend(widget_items);
            row_y += this_h;
        }

        if let Some(viewport) = viewport {
            // The track covers the rows that scroll, not the head above them.
            let track_y = menu_y + menu_pad * 0.5 + sticky_h;
            let track_x = menu_x + menu_w - scrollbar_gutter;
            let scrolling_rows = rows.len() - sticky_rows;
            // Rows per page, as seen from the scroll limit: with it the
            // geometry's own `max_offset` matches the viewport's exactly.
            let page_rows = scrolling_rows - viewport.max_offset;
            if let Some(geometry) = SidebarScrollGeometry::new(
                track_y,
                scroll_body,
                page_rows,
                scrolling_rows,
                viewport.first,
                row_h * 0.75,
            ) {
                self.sidebar_pill_fill(
                    layers,
                    2,
                    euclid::rect(track_x, geometry.thumb_y, scrollbar_w, geometry.thumb_h),
                    scrollbar_w * 0.5,
                    sb.text_idle.mul_alpha(0.42),
                )?;
                // Hit areas wider than the drawn pill, as on the tab list: a
                // 6px target is not something a pointer can find.
                let hit_x = (track_x - 4. * dpi_scale).max(0.);
                let hit_w = (menu_x + menu_w - hit_x).max(1.);
                self.ui_items.push(UIItem {
                    x: hit_x as usize,
                    y: geometry.track_y.round().max(0.) as usize,
                    width: hit_w as usize,
                    height: geometry.track_h.round().max(1.) as usize,
                    item_type: UIItemType::SidebarDropdownScrollTrack,
                });
                self.ui_items.push(UIItem {
                    x: hit_x as usize,
                    y: geometry.thumb_y.round().max(0.) as usize,
                    width: hit_w as usize,
                    height: geometry.thumb_h.round().max(1.) as usize,
                    item_type: UIItemType::SidebarDropdownScrollThumb,
                });
                self.sidebar_dropdown_scroll = Some(SidebarDropdownScroll {
                    geometry,
                    page_rows: (viewport.end - viewport.first).max(1),
                });
            }
        }

        Ok(())
    }

    pub fn paint_sidebar(&mut self, layers: &mut TripleLayerQuadAllocator) -> anyhow::Result<()> {
        // Each region sets its own text size area; whatever happens inside,
        // the Changes panel and the Worktree painted after this see the base.
        self.set_ui_area(crate::termwindow::tgz_ui_text::UiArea::Tabs);
        let painted = self.paint_sidebar_impl(layers);
        self.set_ui_area(crate::termwindow::tgz_ui_text::UiArea::Base);
        painted?;
        // Where the focused control was drawn, for the ring of the next
        // frame. A control that moved is drawn again at once.
        let rect = self.sidebar_kb_focus.as_ref().and_then(|focus| {
            self.ui_items
                .iter()
                .rev()
                .find(|item| {
                    crate::termwindow::tgz_sidebar_focus::same_target(&item.item_type, focus)
                })
                .cloned()
        });
        let moved = rect.as_ref().map(|r| (r.x, r.y, r.width, r.height))
            != self
                .sidebar_kb_focus_rect
                .as_ref()
                .map(|r| (r.x, r.y, r.width, r.height));
        self.sidebar_kb_focus_rect = rect;
        if moved && self.sidebar_kb_focus.is_some() {
            if let Some(window) = self.window.as_ref() {
                window.invalidate();
            }
        }
        Ok(())
    }

    fn paint_sidebar_impl(&mut self, layers: &mut TripleLayerQuadAllocator) -> anyhow::Result<()> {
        self.prune_agent_detection_cache();
        self.settle_sidebar_auto_hide_close();
        let border = self.get_os_border();
        let width = self.sidebar_width();
        if width == 0 {
            return Ok(());
        }

        let left = match self.config.sidebar_position {
            SidebarPosition::Left => border.left.get() as f32,
            SidebarPosition::Right => {
                (self.dimensions.pixel_width as f32 - border.right.get() as f32 - width as f32)
                    .max(0.)
            }
        };
        let top = border.top.get() as f32;
        let height = (self.dimensions.pixel_height as f32
            - border.top.get() as f32
            - border.bottom.get() as f32)
            .max(0.);

        let sb = self.sidebar_palette();
        let active_fg = sb.text_active;
        let inactive_fg = sb.text_idle;
        let hover_fg = sb.text_active;
        let surface = sb.surface;
        let hover_fill = sb.hover_fill;
        let pressed_fill = sb.pressed_fill;
        let active_fill = sb.active_fill;
        let search_fill = sb.search_fill;
        let focused_search_fill = sb.focused_search_fill;
        let divider = sb.divider;
        let accent = active_fg;
        let hovered_item = self
            .last_ui_item
            .as_ref()
            .map(|item| item.item_type.clone());
        let left_pressed = self.current_mouse_buttons.contains(&MousePress::Left);
        let drop_flash = if let Some((tab_idx, started)) = self.sidebar_drop_flash {
            let elapsed = started.elapsed();
            let duration = Duration::from_millis(180);
            if elapsed < duration {
                self.sidebar_wants_animation.set(true);
                *self.has_animation.borrow_mut() = Some(Instant::now() + Duration::from_millis(16));
                Some((tab_idx, 1. - elapsed.as_secs_f32() / duration.as_secs_f32()))
            } else {
                self.sidebar_drop_flash = None;
                None
            }
        } else {
            None
        };

        self.filled_rectangle(
            layers,
            0,
            euclid::rect(left, top, width as f32, height),
            surface,
        )?;
        self.filled_rectangle(
            layers,
            1,
            euclid::rect(left, top, width as f32, height),
            surface,
        )?;
        // The keyboard focus ring, on the background and under every control:
        // the control's own fill, drawn later on this layer, covers its middle.
        if let Some(item) = self
            .sidebar_kb_focus
            .as_ref()
            .and(self.sidebar_kb_focus_rect.clone())
        {
            let dpi_scale = (self.dimensions.dpi as f32 / 96.).clamp(1., 2.5);
            self.paint_focus_ring(
                layers,
                1,
                euclid::rect(
                    item.x as f32,
                    item.y as f32,
                    item.width as f32,
                    item.height as f32,
                ),
                RADIUS * dpi_scale,
                surface,
            )?;
        }

        self.ui_items.push(UIItem {
            x: left as usize,
            y: top as usize,
            width,
            height: height as usize,
            item_type: UIItemType::TabBar(TabBarItem::None),
        });

        // The seam between the sidebar and the terminal. Scaled like the rest of
        // the hand-drawn geometry below, since a fixed 1 physical px is a
        // hairline on a Retina display and effectively disappears.
        let divider_w = (self.dimensions.dpi as f32 / 96.).clamp(1., 2.5).round();
        let divider_x = match self.config.sidebar_position {
            SidebarPosition::Left => left + width as f32 - divider_w,
            SidebarPosition::Right => left,
        };
        self.filled_rectangle(
            layers,
            2,
            euclid::rect(divider_x, top, divider_w, height),
            divider,
        )?;
        let cell_width = self.render_metrics.cell_size.width as usize;
        let cell_height = self.render_metrics.cell_size.height as usize;
        // DPI-scaled geometry for the fixed-size hand-drawn boxes below
        // (compact rail buttons, "+" new-tab button); row_height (used by the
        // expanded search field / tab rows further down) already derives
        // from cell_height directly so it does not need this adjustment.
        let dpi_scale = (self.dimensions.dpi as f32 / 96.).clamp(1., 2.5);
        let row_height = self.sidebar_row_height();
        // Every close control on every row shares one inset, so the tab and
        // pane buttons line up in a single column.
        let close_inset = sidebar_close_inset(dpi_scale);
        let close_reserve = sidebar_close_text_reserve(
            cell_width as f32,
            cell_height as f32,
            row_height as f32,
            close_inset,
        );
        let resize_gap = RESIZE_GRIP_W as f32;
        let item_x = left + INSET;
        let item_w = (width as f32 - INSET * 2.).max(1.);
        let scrollbar_gutter = if self.config.sidebar_scroll_bar {
            SIDEBAR_SCROLLBAR_GUTTER_W
        } else {
            0.
        };
        let content_x = match self.config.sidebar_position {
            SidebarPosition::Left => item_x,
            SidebarPosition::Right => item_x + resize_gap + scrollbar_gutter,
        };
        let content_w = (item_w - resize_gap - scrollbar_gutter).max(1.);
        let sidebar_scrollbar_x = match self.config.sidebar_position {
            SidebarPosition::Left => {
                content_x + content_w + (scrollbar_gutter - SIDEBAR_SCROLLBAR_W).max(0.) * 0.5
            }
            SidebarPosition::Right => {
                item_x + resize_gap + (scrollbar_gutter - SIDEBAR_SCROLLBAR_W).max(0.) * 0.5
            }
        };
        // The top row reserves a square (row_height) at the content column's
        // left for the auto-hide toggle; the search box begins just past it.
        // Tab labels share that same left edge so the "Search tabs..." box and
        // the "1:" / "2:" labels line up in one column (toggle sits top-left).
        let toggle_side = row_height as f32;
        // Only the search box (which shares the search row with the toggle)
        // indents past the toggle; tab labels and "+ New Tab" keep the plain
        // content-column left edge so they line up with the Worktree row
        // instead of being shoved a full toggle-width to the right.
        let list_indent = toggle_side + GAP;
        let text_x = content_x + PAD_X + ACTIVE_TEXT_GAP;
        // Title width runs from the label column to the (reduced) close reserve
        // on the right.
        let text_w = (content_w - PAD_X * 2. - ACTIVE_TEXT_GAP - close_reserve).max(0.);
        let _palette = self.palette().clone();
        let gl_state = self.render_state.as_ref().unwrap();
        let _white_space = gl_state.util_sprites.white_space.texture_coords();
        let _filled_box = gl_state.util_sprites.filled_box.texture_coords();

        // Takes the text and its pixel budget, and derives the cell count from
        // that budget itself. Callers cannot pass a mismatched `cols` because
        // there is no `cols` parameter: handing `render_screen_line` more cells
        // than its pixel width holds is what made labels overhang, since it
        // does not clip a glyph that starts inside the region.
        let render_text = |this: &mut Self,
                           layers: &mut TripleLayerQuadAllocator,
                           text: &str,
                           attrs: &CellAttributes,
                           x: f32,
                           y: f32,
                           pixel_width: f32,
                           fg: LinearRgba,
                           default_bg: LinearRgba|
         -> anyhow::Result<()> {
            let _ = (attrs, default_bg);
            this.paint_chrome_text(layers, text, x, y, pixel_width, fg, false)
        };

        // Hand-drawn "sidebar panel" icon for the auto-hide toggle: a rounded
        // rectangle outline with a divider a third of the way in, i.e. a window
        // split into a narrow sidebar column plus a content area. Drawn from the
        // same rounded-fill primitives as the Worktree folder icon so it stays
        // crisp at any DPI — the previous Nerd Font "columns" glyph rendered
        // blurry and mis-centered inside the small button. `bg` is the button's
        // own fill, used to hollow out the frame's interior.
        let draw_toggle_icon = |this: &mut Self,
                                layers: &mut TripleLayerQuadAllocator,
                                rect: RectF,
                                fg: LinearRgba,
                                bg: LinearRgba|
         -> anyhow::Result<()> {
            let base = (cell_height as f32).min(rect.size.height);
            let iw = (base * 0.82).max(6.);
            let ih = (base * 0.66).max(5.);
            let ix = rect.min_x() + (rect.size.width - iw) * 0.5;
            let iy = rect.min_y() + (rect.size.height - ih) * 0.5;
            let stroke = (1.5 * dpi_scale).max(1.);
            let radius = (2.5 * dpi_scale).min(ih * 0.5);
            // Outer frame, then punch the interior with the button background to
            // leave a `stroke`-wide rounded border.
            this.sidebar_rounded_fill(layers, 2, euclid::rect(ix, iy, iw, ih), radius, fg)?;
            this.sidebar_rounded_fill(
                layers,
                2,
                euclid::rect(
                    ix + stroke,
                    iy + stroke,
                    (iw - 2. * stroke).max(1.),
                    (ih - 2. * stroke).max(1.),
                ),
                (radius - stroke).max(0.5),
                bg,
            )?;
            // Sidebar divider ~1/3 in from the left, spanning the inner height.
            let divider_x = ix + (iw * 0.34).max(stroke * 2.);
            this.filled_rectangle(
                layers,
                2,
                euclid::rect(divider_x, iy + stroke, stroke, (ih - 2. * stroke).max(1.)),
                fg,
            )?;
            Ok(())
        };

        // The Changes toggle. Every layout draws it -- the expanded sidebar at
        // any width and the collapsed rail -- so the panel is always one click
        // away; only the box it is given differs. `hit` is the clickable
        // `(x, width)`: the rail lets a click anywhere across it count.
        // The square toggles at the bottom of the sidebar: Changes (`±`) and
        // the agent toolbelt. `on` paints the button lit.
        let paint_square_toggle = |this: &mut Self,
                                   layers: &mut TripleLayerQuadAllocator,
                                   (item_type, glyph, on): (UIItemType, &str, bool),
                                   (x, y, w, h): (f32, f32, f32, f32),
                                   radius: f32,
                                   hit: (f32, f32),
                                   label: Option<&str>|
         -> anyhow::Result<()> {
            let hovered = hovered_item.as_ref() == Some(&item_type);
            let pressed =
                hovered && left_pressed && this.pressed_ui_item.as_ref() == Some(&item_type);
            let bg = if pressed {
                pressed_fill
            } else if hovered {
                hover_fill
            } else if on {
                sb.active_fill
            } else {
                search_fill
            };
            let offset = if pressed { 1. } else { 0. };
            this.sidebar_bordered_fill(
                layers,
                1,
                euclid::rect(x, y + offset, w, h),
                radius.min(w * 0.5),
                dpi_scale.max(1.),
                bg,
                sb.row_border,
            )?;
            let fg = if hovered || on {
                hover_fg
            } else {
                inactive_fg.mul_alpha(0.86)
            };
            // Icon alone, or icon and label as one centred group.
            let label_w = label.map_or(0., |l| {
                this.ui_text_width(crate::termwindow::tgz_ui_text::UiFont::Regular, l)
            });
            let group_w = cell_width as f32
                + if label.is_some() {
                    ACTION_ICON_GAP + label_w
                } else {
                    0.
                };
            let group_x = x + ((w - group_w) * 0.5).max(0.);
            let text_y = y + offset + (h - cell_height as f32) * 0.5;
            render_text(
                this,
                layers,
                glyph,
                &CellAttributes::default(),
                group_x,
                text_y,
                cell_width as f32,
                fg,
                bg,
            )?;
            if let Some(label) = label {
                render_text(
                    this,
                    layers,
                    label,
                    &CellAttributes::default(),
                    group_x + cell_width as f32 + ACTION_ICON_GAP,
                    text_y,
                    label_w + 0.5,
                    fg,
                    bg,
                )?;
            }
            this.ui_items.push(UIItem {
                x: hit.0 as usize,
                y: y as usize,
                width: hit.1 as usize,
                height: h as usize,
                item_type,
            });
            Ok(())
        };
        let paint_changes_button = |this: &mut Self,
                                    layers: &mut TripleLayerQuadAllocator,
                                    rect: (f32, f32, f32, f32),
                                    radius: f32,
                                    hit: (f32, f32),
                                    label: Option<&str>|
         -> anyhow::Result<()> {
            let on = this.diff_panel_shown();
            paint_square_toggle(
                this,
                layers,
                (
                    UIItemType::SidebarDiffPanelButton,
                    SIDEBAR_CHANGES_GLYPH,
                    on,
                ),
                rect,
                radius,
                hit,
                label,
            )
        };
        let paint_toolbelt_toggle = |this: &mut Self,
                                     layers: &mut TripleLayerQuadAllocator,
                                     rect: (f32, f32, f32, f32),
                                     radius: f32,
                                     hit: (f32, f32),
                                     label: Option<&str>|
         -> anyhow::Result<()> {
            let on = !this.pane_toolbelt_hidden;
            paint_square_toggle(
                this,
                layers,
                (
                    UIItemType::SidebarToolbeltToggle,
                    SIDEBAR_TOOLBELT_GLYPH,
                    on,
                ),
                rect,
                radius,
                hit,
                label,
            )
        };
        // Lit while secure input is actually held, whether pinned or engaged
        // by a password prompt; a click flips the pin.
        let paint_secure_input_toggle = |this: &mut Self,
                                         layers: &mut TripleLayerQuadAllocator,
                                         rect: (f32, f32, f32, f32),
                                         radius: f32,
                                         hit: (f32, f32),
                                         label: Option<&str>|
         -> anyhow::Result<()> {
            let on = crate::secure_input::is_held();
            paint_square_toggle(
                this,
                layers,
                (
                    UIItemType::SidebarSecureInputToggle,
                    SIDEBAR_SECURE_INPUT_GLYPH,
                    on,
                ),
                rect,
                radius,
                hit,
                label,
            )
        };

        if self.config.sidebar_auto_hide && !self.sidebar_auto_hide_open {
            let tabs: Vec<_> = self
                .tab_bar
                .items()
                .iter()
                .filter_map(|entry| match entry.item {
                    TabBarItem::Tab { tab_idx, active } => {
                        let (title, _, _) = self.sidebar_tab_labels(tab_idx, &entry.title);
                        Some((tab_idx, active, title))
                    }
                    _ => None,
                })
                .collect();

            let rail_side = sidebar_rail_icon_side(width as f32, cell_height as f32, dpi_scale);
            let rail_radius = (RADIUS * dpi_scale).min(rail_side * 0.5);
            let rail_x = left + (width as f32 - rail_side) * 0.5;
            let row_stride = rail_side + GAP;
            // Auto-hide toggle occupies the first rail slot so it stays
            // reachable to turn auto-hide back off from the collapsed rail.
            let toggle_top = top + INSET;
            let toggle_rect = euclid::rect(rail_x, toggle_top, rail_side, rail_side);
            let toggle_bg = self.paint_sidebar_autohide_toggle(
                layers,
                toggle_rect,
                dpi_scale,
                &hovered_item,
                left_pressed,
                surface,
                inactive_fg,
                hover_fill,
                pressed_fill,
            )?;
            let toggle_hovered = hovered_item.as_ref() == Some(&UIItemType::SidebarAutoHideToggle);
            let toggle_fg = if toggle_hovered {
                hover_fg
            } else if self.config.sidebar_auto_hide {
                accent
            } else {
                inactive_fg.mul_alpha(0.75)
            };
            draw_toggle_icon(self, layers, toggle_rect, toggle_fg, toggle_bg)?;
            let list_top = toggle_top + row_stride;
            let new_tab_y = top + height - INSET - rail_side;
            // The launcher takes the slot directly above "+", so the tab list
            // must give up that stride or it would paint over the button.
            let rail_launcher_entry = self.agent_launcher_default();
            // SSH quick-launch rail slot sits directly above "+"; the agent
            // rail slot (if any) sits one more stride above that. When neither
            // is present, list_bottom collapses to the new-tab row.
            let ssh_rail_present = !self.ssh_quick_launch_entries().is_empty();
            let ssh_rail_y = if ssh_rail_present {
                Some(new_tab_y - row_stride)
            } else {
                None
            };
            let rail_launch_y = rail_launcher_entry
                .as_ref()
                .map(|_| ssh_rail_y.unwrap_or(new_tab_y) - row_stride);
            // The Changes toggle tops the stack of bottom buttons, with the
            // toolbelt toggle above it.
            let changes_rail_y = self
                .config
                .diff_panel
                .enabled
                .then(|| rail_launch_y.or(ssh_rail_y).unwrap_or(new_tab_y) - row_stride);
            let toolbelt_rail_y = self.sidebar_toolbelt_toggle_shown().then(|| {
                changes_rail_y
                    .or(rail_launch_y)
                    .or(ssh_rail_y)
                    .unwrap_or(new_tab_y)
                    - row_stride
            });
            // The Secure Keyboard Entry lock tops the whole stack.
            let secure_rail_y = self.sidebar_secure_input_toggle_shown().then(|| {
                toolbelt_rail_y
                    .or(changes_rail_y)
                    .or(rail_launch_y)
                    .or(ssh_rail_y)
                    .unwrap_or(new_tab_y)
                    - row_stride
            });
            let list_bottom = secure_rail_y
                .or(toolbelt_rail_y)
                .or(changes_rail_y)
                .or(rail_launch_y)
                .or(ssh_rail_y)
                .unwrap_or(new_tab_y);
            let list_height = (list_bottom - GAP - list_top).max(0.);
            let visible_rows = ((list_height + GAP) / row_stride).floor().max(0.) as usize;
            let max_offset = tabs.len().saturating_sub(visible_rows);
            if self.sidebar_scroll_offset > max_offset {
                self.sidebar_scroll_offset = max_offset;
            }

            self.ui_items.push(UIItem {
                x: left as usize,
                y: list_top as usize,
                width,
                height: list_height as usize,
                item_type: UIItemType::SidebarTabList,
            });

            let mut rail_y = list_top;
            let row_tab_ids_rail = self.mux_tab_ids();
            for (tab_idx, active, title) in tabs
                .into_iter()
                .skip(self.sidebar_scroll_offset)
                .take(visible_rows)
            {
                let tab_type = UIItemType::SidebarTab { tab_idx, active };
                let tab_hovered = hovered_item.as_ref() == Some(&tab_type);
                let tab_pressed =
                    left_pressed && tab_hovered && self.pressed_ui_item.as_ref() == Some(&tab_type);
                let (symbol, icon_color, rail_agent) =
                    self.sidebar_compact_tab_icon(tab_idx, &title);
                // A tab or group colour takes the place of the vendor's.
                let rail_colors = row_tab_ids_rail
                    .get(tab_idx)
                    .map(|tab| self.sidebar_tab_row_colors(*tab));
                let icon_color = rail_colors
                    .and_then(|colors| colors.bg)
                    .map(opaque)
                    .unwrap_or(icon_color);
                // Exited-unseen: the agent finished while this window was
                // unfocused and was never seen. Dim the tile so it reads as
                // "needs attention, but already done". Experimental.
                let unseen_exited = {
                    let mux = Mux::get();
                    let mut unseen = false;
                    if let Some(window) = mux.get_window(self.mux_window_id) {
                        if let Some(tab) = window.get_tab_at_idx(tab_idx) {
                            if let Some(pane) = tab.get_active_pane() {
                                unseen = self.pane_queue_state(pane.pane_id()).1;
                            }
                        }
                    }
                    unseen
                };
                let tab_bg = if active {
                    lerp_rgba(icon_color, surface, 0.16)
                } else if tab_pressed {
                    lerp_rgba(icon_color, surface, 0.30)
                } else if tab_hovered {
                    lerp_rgba(icon_color, surface, 0.42)
                } else {
                    lerp_rgba(icon_color, surface, 0.58)
                };
                let tab_bg = if unseen_exited {
                    tab_bg.mul_alpha(0.5)
                } else {
                    tab_bg
                };
                let tab_offset = if tab_pressed { 1. } else { 0. };
                // Same per-row animation the expanded tab row derives, keyed on
                // the agent's pane: spin, the one-shot resolve ripple, the
                // standing waiting glow and the enter fade. The rail used to
                // draw only the raw spin, so a finished or blocked agent's tile
                // lost the marks its full-width row still carried.
                let anim = rail_agent
                    .as_ref()
                    .map(|(pane_id, agent)| self.agent_row_animation(*pane_id, &agent.status))
                    .unwrap_or_else(AgentRowAnimation::still);
                // Only the flat fills and the text ride the enter fade; the ring
                // painters punch their own interior back out, so they need the
                // unfaded tile colour, exactly as the expanded row does it.
                let faded_tab_bg = tab_bg.mul_alpha(anim.enter);
                let tile_rect = euclid::rect(rail_x, rail_y + tab_offset, rail_side, rail_side);
                let ring_stroke = (2. * dpi_scale).max(2.);
                let tile_hairline = dpi_scale.max(1.);
                match anim.ring_treatment() {
                    AgentRowRing::Spin(_) => {
                        // The same round, one-colour ring a running tab's
                        // row has, drawn around the tile's icon.
                        self.sidebar_rounded_fill(layers, 1, tile_rect, rail_radius, faded_tab_bg)?;
                        self.schedule_sidebar_frame(next_ring_step_due());
                        let phase = ring_turn_phase(AGENT_PULSE_EPOCH.elapsed());
                        let inset = (2. * dpi_scale).round();
                        self.paint_ring(
                            layers,
                            2,
                            rail_x + inset,
                            rail_y + tab_offset + inset,
                            rail_side - inset * 2.,
                            ring_stroke,
                            Some(lerp_rgba(surface, active_fg, 0.20)),
                            &[(sb.ring.b, phase, 0.30)],
                        )?;
                    }
                    AgentRowRing::Waiting => self.paint_agent_waiting_glow(
                        layers,
                        1,
                        tile_rect,
                        rail_radius,
                        sb.ring,
                        tab_bg,
                        tile_hairline,
                    )?,
                    AgentRowRing::Resolve(intensity) => self.paint_agent_resolve_ring(
                        layers,
                        1,
                        tile_rect,
                        rail_radius,
                        sb.ring,
                        tab_bg,
                        tile_hairline,
                        intensity,
                    )?,
                    AgentRowRing::None => {
                        self.sidebar_rounded_fill(layers, 1, tile_rect, rail_radius, faded_tab_bg)?;
                        // A working agent whose ring may not turn still gets
                        // it, held still and whole, as on its expanded row.
                        if rail_agent
                            .as_ref()
                            .is_some_and(|(_, agent)| agent_is_working(&agent.status))
                        {
                            let inset = (2. * dpi_scale).round();
                            let running = self
                                .user_chrome_color(|c| c.ring_running)
                                .unwrap_or(sb.ring.b);
                            self.paint_ring(
                                layers,
                                2,
                                rail_x + inset,
                                rail_y + tab_offset + inset,
                                rail_side - inset * 2.,
                                ring_stroke,
                                None,
                                &[(running, 0., 1.)],
                            )?;
                        }
                    }
                }
                if active {
                    let rail_w = 3.;
                    let active_x = match self.config.sidebar_position {
                        SidebarPosition::Left => rail_x - 4.,
                        SidebarPosition::Right => rail_x + rail_side + 1.,
                    };
                    let breathe = self.sidebar_rail_breathe();
                    self.paint_active_rail(
                        layers,
                        2,
                        euclid::rect(
                            active_x,
                            rail_y + tab_offset + rail_side * 0.22,
                            rail_w,
                            rail_side * 0.56,
                        ),
                        sb.ring,
                        surface,
                        breathe,
                    )?;
                }

                // Centred on its ink, in the chrome font, so it sits in the
                // middle of the tile and of the ring around it. It used to be
                // laid out in terminal cells, which put a two-letter label
                // ("Cl") visibly left of the ring's centre.
                use crate::termwindow::tgz_ui_text::UiFont;
                let label_font = UiFont::Medium;
                let mut symbol = symbol;
                if symbol.chars().count() > 1
                    && self.ui_text_width(label_font, &symbol) > rail_side * 0.62
                {
                    symbol = symbol.chars().take(1).collect();
                }
                let label_fg = match rail_colors.and_then(|colors| colors.fg) {
                    Some(fg) => fg.mul_alpha(anim.enter),
                    None => contrast_label_color(faded_tab_bg, sb.text_active),
                };
                self.paint_ui_text_centered(
                    layers,
                    label_font,
                    &symbol,
                    rail_x + rail_side * 0.5,
                    rail_y + tab_offset + rail_side * 0.5,
                    label_fg,
                )?;
                // Agent status dot, tucked into the icon box's top corner on the
                // side away from the active-tab rail so the two never collide.
                // Follows `tab_offset` so it stays put when the tab is pressed.
                // Hidden while the ring turns — it would read as a static pip
                // come loose from the moving outline, same call the expanded
                // row makes — and it rides the enter fade with the tile.
                if let Some((rail_pane_id, agent)) = &rail_agent {
                    if anim.shows_status_dot() {
                        let dot_size = sidebar_status_dot_size(cell_height as f32);
                        let inset = 1.5;
                        let dot_x = match self.config.sidebar_position {
                            SidebarPosition::Left => rail_x + rail_side - dot_size - inset,
                            SidebarPosition::Right => rail_x + inset,
                        };
                        let dot_base = if active { accent } else { icon_color };
                        // A wait you have seen is "ready": no amber dot.
                        let dot_waiting = if self.agent_waits_unseen(*rail_pane_id, &agent.status) {
                            sb.ring.waiting
                        } else {
                            dot_base
                        };
                        let dot_color = agent_status_dot_accent(
                            &agent.status,
                            dot_base,
                            faded_tab_bg,
                            self.agent_dot_pulse(agent),
                            sb.ring.pulse,
                            dot_waiting,
                        )
                        .mul_alpha(anim.enter);
                        self.sidebar_pill_fill(
                            layers,
                            2,
                            euclid::rect(dot_x, rail_y + tab_offset + inset, dot_size, dot_size),
                            dot_size * 0.5,
                            dot_color,
                        )?;
                    }
                }

                self.ui_items.push(UIItem {
                    x: left as usize,
                    y: rail_y as usize,
                    width,
                    height: rail_side as usize,
                    item_type: tab_type,
                });
                rail_y += row_stride;
            }

            if let Some(changes_y) = changes_rail_y {
                paint_changes_button(
                    self,
                    layers,
                    (rail_x, changes_y, rail_side, rail_side),
                    rail_radius,
                    (left, width as f32),
                    None,
                )?;
            }
            if let Some(toolbelt_y) = toolbelt_rail_y {
                paint_toolbelt_toggle(
                    self,
                    layers,
                    (rail_x, toolbelt_y, rail_side, rail_side),
                    rail_radius,
                    (left, width as f32),
                    None,
                )?;
            }
            if let Some(secure_y) = secure_rail_y {
                paint_secure_input_toggle(
                    self,
                    layers,
                    (rail_x, secure_y, rail_side, rail_side),
                    rail_radius,
                    (left, width as f32),
                    None,
                )?;
            }

            // SSH quick-launch rail slot, directly above "+". A flat glyph
            // pair (`>_`) instead of a per-adapter badge: this row opens the
            // dropdown rather than launching a single default connection.
            if let Some(ssh_y) = ssh_rail_y {
                let ssh_type = UIItemType::SidebarSshLaunchButton;
                let ssh_hovered = hovered_item.as_ref() == Some(&ssh_type);
                let ssh_pressed =
                    ssh_hovered && left_pressed && self.pressed_ui_item.as_ref() == Some(&ssh_type);
                let ssh_bg = if ssh_pressed {
                    pressed_fill
                } else if ssh_hovered {
                    hover_fill
                } else {
                    search_fill
                };
                let ssh_offset = if ssh_pressed { 1. } else { 0. };
                self.sidebar_bordered_fill(
                    layers,
                    1,
                    euclid::rect(rail_x, ssh_y + ssh_offset, rail_side, rail_side),
                    rail_radius,
                    dpi_scale.max(1.),
                    ssh_bg,
                    sb.row_border,
                )?;
                let mut symbol = ">_".to_string();
                let mut symbol_w = 2. * cell_width as f32;
                if symbol_w + 4. > rail_side {
                    symbol = symbol.chars().take(1).collect();
                    symbol_w = cell_width as f32;
                }
                render_text(
                    self,
                    layers,
                    &symbol,
                    &CellAttributes::default(),
                    rail_x + (rail_side - symbol_w) * 0.5,
                    ssh_y + ssh_offset + (rail_side - cell_height as f32) * 0.5,
                    symbol_w,
                    if ssh_hovered {
                        hover_fg
                    } else {
                        inactive_fg.mul_alpha(0.86)
                    },
                    ssh_bg,
                )?;
                self.ui_items.push(UIItem {
                    x: left as usize,
                    y: ssh_y as usize,
                    width,
                    height: rail_side as usize,
                    item_type: ssh_type,
                });
            }

            if let (Some(entry), Some(launch_y)) = (rail_launcher_entry, rail_launch_y) {
                let launch_type = UIItemType::SidebarAgentLaunchButton;
                let launch_hovered = hovered_item.as_ref() == Some(&launch_type);
                let launch_pressed = launch_hovered
                    && left_pressed
                    && self.pressed_ui_item.as_ref() == Some(&launch_type);
                let launch_bg = if launch_pressed {
                    pressed_fill
                } else if launch_hovered {
                    hover_fill
                } else {
                    search_fill
                };
                let launch_offset = if launch_pressed { 1. } else { 0. };
                self.sidebar_bordered_fill(
                    layers,
                    1,
                    euclid::rect(rail_x, launch_y + launch_offset, rail_side, rail_side),
                    rail_radius,
                    dpi_scale.max(1.),
                    launch_bg,
                    sb.row_border,
                )?;
                // Same 2-char badge the tab icons use, dropping to 1 char when
                // the rail is too narrow for both glyphs.
                let mut symbol = entry.short_label.clone();
                let symbol_w = symbol.chars().count().max(1) as f32 * cell_width as f32;
                let symbol_w = if symbol_w + 4. > rail_side {
                    symbol = symbol.chars().take(1).collect();
                    cell_width as f32
                } else {
                    symbol_w
                };
                render_text(
                    self,
                    layers,
                    &symbol,
                    &CellAttributes::default(),
                    rail_x + (rail_side - symbol_w) * 0.5,
                    launch_y + launch_offset + (rail_side - cell_height as f32) * 0.5,
                    symbol_w,
                    if launch_hovered {
                        entry.color
                    } else {
                        entry.color.mul_alpha(0.88)
                    },
                    launch_bg,
                )?;
                self.ui_items.push(UIItem {
                    x: left as usize,
                    y: launch_y as usize,
                    width,
                    height: rail_side as usize,
                    item_type: launch_type,
                });
            }

            let new_tab_type = UIItemType::SidebarNewTabButton;
            let new_tab_hovered = hovered_item.as_ref() == Some(&new_tab_type);
            let new_tab_pressed = new_tab_hovered && left_pressed;
            let new_tab_bg = if new_tab_pressed {
                pressed_fill
            } else if new_tab_hovered {
                hover_fill
            } else {
                search_fill
            };
            let new_tab_offset = if new_tab_pressed { 1. } else { 0. };
            self.sidebar_bordered_fill(
                layers,
                1,
                euclid::rect(rail_x, new_tab_y + new_tab_offset, rail_side, rail_side),
                rail_radius,
                dpi_scale.max(1.),
                new_tab_bg,
                sb.row_border,
            )?;
            render_text(
                self,
                layers,
                "+",
                &CellAttributes::default(),
                rail_x + (rail_side - cell_width as f32) * 0.5,
                new_tab_y + new_tab_offset + (rail_side - cell_height as f32) * 0.5,
                cell_width as f32,
                if new_tab_hovered {
                    hover_fg
                } else {
                    inactive_fg.mul_alpha(0.86)
                },
                new_tab_bg,
            )?;
            self.ui_items.push(UIItem {
                x: left as usize,
                y: new_tab_y as usize,
                width,
                height: rail_side as usize,
                item_type: new_tab_type,
            });

            // Waiting-queue footer: a compact "● N" chip at the very bottom of
            // the collapsed rail. Hidden when nothing waits. Clicking jumps to
            // the oldest waiting pane (same target CycleWaitingAgent reaches).
            if self.config.agent_ui.enabled {
                let waiting = self.waiting_queue();
                if !waiting.is_empty() {
                    let counter_y = new_tab_y + rail_side + 2.;
                    let counter_h = (top + height) - counter_y - 2.;
                    if counter_h > 4. {
                        let counter_type = UIItemType::SidebarWaitingCounter;
                        let counter_hovered = hovered_item.as_ref() == Some(&counter_type);
                        let label = format!("● {}", waiting.len());
                        let mut counter_attrs = CellAttributes::default();
                        counter_attrs.set_intensity(Intensity::Bold);
                        let counter_fg = if counter_hovered {
                            accent
                        } else {
                            inactive_fg.mul_alpha(0.92)
                        };
                        let counter_label_y =
                            counter_y + ((counter_h - cell_height as f32).max(0.)) * 0.5;
                        render_text(
                            self,
                            layers,
                            &label,
                            &counter_attrs,
                            left + 4.,
                            counter_label_y,
                            (width as f32 - 8.).max(0.),
                            counter_fg,
                            surface,
                        )?;
                        self.ui_items.push(UIItem {
                            x: left as usize,
                            y: counter_y as usize,
                            width,
                            height: counter_h as usize,
                            item_type: counter_type,
                        });
                    }
                } else {
                    // Nothing waiting: show a compact token total across this
                    // window's agent panes instead, so the rail still surfaces
                    // aggregate activity at a glance.
                    let tokens = self.agent_token_total();
                    if tokens > 0 {
                        let counter_y = new_tab_y + rail_side + 2.;
                        let counter_h = (top + height) - counter_y - 2.;
                        if counter_h > 4. {
                            let label = format!("Σ {}", format_tokens(tokens));
                            let counter_label_y =
                                counter_y + ((counter_h - cell_height as f32).max(0.)) * 0.5;
                            let counter_fg = inactive_fg.mul_alpha(0.7);
                            render_text(
                                self,
                                layers,
                                &label,
                                &CellAttributes::default(),
                                left + 4.,
                                counter_label_y,
                                (width as f32 - 8.).max(0.),
                                counter_fg,
                                surface,
                            )?;
                        }
                    }
                }
            }

            self.ui_items.push(UIItem {
                x: match self.config.sidebar_position {
                    SidebarPosition::Left => {
                        left as usize + width.saturating_sub(AUTO_HIDE_RESIZE_GRIP_W)
                    }
                    SidebarPosition::Right => left as usize,
                },
                y: top as usize,
                width: AUTO_HIDE_RESIZE_GRIP_W,
                height: height as usize,
                item_type: UIItemType::SidebarResize { start_width: width },
            });

            return Ok(());
        }

        let mut y = top + INSET;
        if width > 96 {
            // Auto-hide toggle sits top-left as a square; the search box fills
            // the rest of the row to its right, its left edge flush with the
            // tab-label column below (content_x + list_indent). Keeping toggle
            // and search on one row means the tab list starts right below with
            // no leftover gap up top.
            // On the tab rows' left edge (`item_x`), not the content column's:
            // with the sidebar on the right the content column starts past the
            // resize grip and the list's scroll bar gutter, which the top row
            // does not have, and the toggle stood off the rows by both.
            let toggle_rect = euclid::rect(item_x, y, toggle_side, toggle_side);
            let toggle_bg = self.paint_sidebar_autohide_toggle(
                layers,
                toggle_rect,
                dpi_scale,
                &hovered_item,
                left_pressed,
                surface,
                inactive_fg,
                hover_fill,
                pressed_fill,
            )?;
            let toggle_hovered = hovered_item.as_ref() == Some(&UIItemType::SidebarAutoHideToggle);
            let toggle_fg = if toggle_hovered {
                hover_fg
            } else if self.config.sidebar_auto_hide {
                accent
            } else {
                inactive_fg.mul_alpha(0.75)
            };
            draw_toggle_icon(self, layers, toggle_rect, toggle_fg, toggle_bg)?;

            let search_x = item_x + list_indent;
            // Extend the search box to the tab-row pill's right edge
            // (item_x + item_w) so it lines up with the highlighted tab rows
            // below, which span the full item width rather than stopping short
            // at the scrollbar gutter / resize grip.
            let search_w = (item_x + item_w - search_x).max(1.);
            let search_text_x = search_x + PAD_X + ACTIVE_TEXT_GAP;
            // Measured from the text origin to the pill's inner right edge. The
            // old budget was `search_w - PAD_X * 2` while the origin was inset
            // by `PAD_X + ACTIVE_TEXT_GAP`, so the text's right bound landed
            // 3px from the pill edge instead of the intended inset.
            let search_text_w = (search_x + search_w - PAD_X - search_text_x).max(0.);

            let focused = self.sidebar_search.is_some() || self.tab_group_edit.is_some();
            let search_hovered = hovered_item.as_ref() == Some(&UIItemType::SidebarSearch);
            let search_pressed = search_hovered && left_pressed;
            let search_bg = if focused {
                focused_search_fill
            } else if search_pressed {
                pressed_fill
            } else if search_hovered {
                hover_fill
            } else {
                search_fill
            };
            let search_offset = if search_pressed { 1. } else { 0. };
            let search_rect =
                euclid::rect(search_x, y + search_offset, search_w, row_height as f32);
            // row_height (self.sidebar_row_height()) already derives its
            // height directly from the DPI-scaled cell height, so no
            // additional height derivation is needed here; only the corner
            // radius (an unscaled px constant) needs the dpi_scale idiom.
            let search_radius = (RADIUS * dpi_scale).min(row_height as f32 * 0.5);
            if focused {
                self.sidebar_rounded_fill(
                    layers,
                    1,
                    euclid::rect(
                        search_rect.min_x() - 1.,
                        search_rect.min_y() - 1.,
                        search_rect.width() + 2.,
                        search_rect.height() + 2.,
                    ),
                    search_radius + dpi_scale,
                    // Blended, not translucent: the corner sprites of a
                    // rounded fill do not carry alpha.
                    lerp_rgba(surface, accent, 0.55),
                )?;
            }
            self.sidebar_bordered_fill(
                layers,
                1,
                search_rect,
                search_radius,
                dpi_scale.max(1.),
                search_bg,
                sb.row_border,
            )?;

            // A typed query keeps its *tail*, so the caret you are typing at
            // stays visible. The placeholder steps down through shorter forms
            // and is dropped entirely rather than shown as a truncated stub.
            self.set_ui_area(crate::termwindow::tgz_ui_text::UiArea::Buttons);
            let search_font = crate::termwindow::tgz_ui_text::UiFont::Regular;
            // While a group is being named the field is that prompt.
            let typing = match &self.tab_group_edit {
                Some(edit) => Some(format!("Group name: {}", edit.text)),
                None => self
                    .sidebar_search
                    .as_ref()
                    .map(|state| state.query.clone()),
            };
            let search_text = match &typing {
                Some(typed) => {
                    let mut full = format!("{typed}|");
                    while full.chars().count() > 1
                        && self.ui_text_width(search_font, &full) > search_text_w
                    {
                        full.remove(0);
                    }
                    Some(full)
                }
                None => SEARCH_PLACEHOLDER_LABELS
                    .iter()
                    .find(|label| self.ui_text_width(search_font, label) <= search_text_w)
                    .map(|label| label.to_string()),
            };
            let search_fg = if focused || search_hovered {
                hover_fg
            } else {
                inactive_fg.mul_alpha(0.62)
            };
            if let Some(search_text) = &search_text {
                let line_height = self.ui_line_height(search_font);
                self.paint_ui_text(
                    layers,
                    search_font,
                    search_text,
                    search_text_x,
                    y + search_offset + (row_height as f32 - line_height) * 0.5,
                    search_text_w,
                    search_fg,
                    crate::termwindow::tgz_ui_text::Align::Left,
                )?;
            }
            self.ui_items.push(UIItem {
                x: search_x as usize,
                y: y as usize,
                width: search_w as usize,
                height: row_height,
                item_type: UIItemType::SidebarSearch,
            });
            self.sidebar_search_anchor = Some((search_x, y + row_height as f32, search_w));
            y += row_height as f32 + GAP;
        } else {
            // Narrow sidebar: no search field is drawn, so the toggle keeps
            // its own row at the top-left of the content column.
            // On the tab rows' left edge (`item_x`), not the content column's:
            // with the sidebar on the right the content column starts past the
            // resize grip and the list's scroll bar gutter, which the top row
            // does not have, and the toggle stood off the rows by both.
            let toggle_rect = euclid::rect(item_x, y, toggle_side, toggle_side);
            let toggle_bg = self.paint_sidebar_autohide_toggle(
                layers,
                toggle_rect,
                dpi_scale,
                &hovered_item,
                left_pressed,
                surface,
                inactive_fg,
                hover_fill,
                pressed_fill,
            )?;
            let toggle_hovered = hovered_item.as_ref() == Some(&UIItemType::SidebarAutoHideToggle);
            let toggle_fg = if toggle_hovered {
                hover_fg
            } else if self.config.sidebar_auto_hide {
                accent
            } else {
                inactive_fg.mul_alpha(0.75)
            };
            draw_toggle_icon(self, layers, toggle_rect, toggle_fg, toggle_bg)?;
            y += toggle_side + GAP;
        }

        // Refresh the state before calculating the tab-list bounds so the
        // agent section reserves the same height that it will render below.
        if self.config.agent_ui.section.enabled {
            self.update_agent_herd_state();
        }
        self.sync_tab_groups();
        self.sync_tab_colors();
        self.set_ui_area(crate::termwindow::tgz_ui_text::UiArea::Tabs);
        let rows = self.sidebar_rows();

        let tab_list_top = y;
        // row_height (self.sidebar_row_height()) already derives its height
        // directly from the DPI-scaled cell height, so rows already enclose
        // the glyphs; only the corner radius (an unscaled px constant) needs
        // dpi_scale applied.
        let tab_row_radius = (RADIUS * dpi_scale).min(row_height as f32 * 0.5);
        let ring_radius = (RING_RADIUS * dpi_scale).min(row_height as f32 * 0.5);
        let _ring_stroke = sidebar_ring_stroke(dpi_scale);
        let hairline = dpi_scale.max(1.);
        let new_tab_y = top + height - INSET - row_height as f32;
        let tab_list_bottom = self.sidebar_tab_list_bottom(top, height, row_height as f32);
        let tab_list_height = (tab_list_bottom - tab_list_top).max(0.);
        let row_heights = self.sidebar_row_heights(&rows);
        let tab_row_height = self.sidebar_tab_row_height();
        let header_row_height = self.sidebar_header_row_height();
        let child_row_height = self.sidebar_child_row_height();
        let max_offset = sidebar_max_scroll_offset(&row_heights, tab_list_height, GAP);
        if self.sidebar_scroll_offset > max_offset {
            self.sidebar_scroll_offset = max_offset;
        }
        let visible_rows = sidebar_rows_fitting(
            &row_heights,
            self.sidebar_scroll_offset,
            tab_list_height,
            GAP,
        );
        let list_scrolls = max_offset > 0;

        self.ui_items.push(UIItem {
            x: content_x as usize,
            y: tab_list_top as usize,
            width: content_w as usize,
            height: tab_list_height as usize,
            item_type: UIItemType::SidebarTabList,
        });

        let _total_tabs = rows.len();
        // The scrollbar gutter only earns its width while the list can scroll.
        // Reserving it always parked every row's Copy and close controls 30px
        // short of the edge -- dead space the title could have had.
        let reclaimed = if list_scrolls { 0. } else { scrollbar_gutter };
        let row_content_x = match self.config.sidebar_position {
            SidebarPosition::Left => content_x,
            SidebarPosition::Right => content_x - reclaimed,
        };
        let row_content_w = content_w + reclaimed;
        let row_text_w = text_w + reclaimed;
        let row_text_x = text_x + (row_content_x - content_x);
        // Tab ids by index, once per paint: a row's own colour is keyed by
        // its tab.
        let row_tab_ids = self.mux_tab_ids();
        for row in rows
            .into_iter()
            .skip(self.sidebar_scroll_offset)
            .take(visible_rows)
        {
            let (tab_idx, active, title, metadata, branch, pane_count, expanded) = match row {
                SidebarRow::Tab {
                    tab_idx,
                    active,
                    title,
                    metadata,
                    branch,
                    pane_count,
                    expanded,
                } => (
                    tab_idx, active, title, metadata, branch, pane_count, expanded,
                ),
                SidebarRow::GroupHeader {
                    group_idx,
                    name,
                    collapsed,
                    waiting,
                } => {
                    use crate::termwindow::tgz_ui_text::{Align, UiFont};
                    let row_height = header_row_height;
                    let header_type = UIItemType::SidebarGroupHeader { group_idx };
                    let delete_type = UIItemType::SidebarGroupDelete { group_idx };
                    let delete_hovered = hovered_item.as_ref() == Some(&delete_type);
                    let header_hovered =
                        hovered_item.as_ref() == Some(&header_type) || delete_hovered;
                    let can_delete = {
                        let groups = self.tab_groups.borrow();
                        groups
                            .groups()
                            .get(group_idx)
                            .is_some_and(|group| groups.can_delete(&group.id))
                    };
                    let font = UiFont::SmallMedium;
                    // The label sits low in its row, close to the tabs it
                    // heads, so the space above it separates the groups.
                    let text_y = y + row_height as f32 - self.ui_line_height(font) - 3. * dpi_scale;
                    // The × zone is reserved whether or not it shows, so the
                    // name and "N waiting" never move under the pointer.
                    let delete_x = row_content_x + row_content_w - CLOSE_ZONE_W;
                    let delete_geometry = sidebar_close_geometry(
                        cell_width as f32,
                        cell_height as f32,
                        row_height as f32,
                        close_inset,
                    );
                    let row_text_w = if can_delete {
                        (delete_x + delete_geometry.button_dx - GAP - row_text_x)
                            .min(row_text_w)
                            .max(0.)
                    } else {
                        row_text_w
                    };
                    let fg = if header_hovered {
                        hover_fg
                    } else {
                        inactive_fg.mul_alpha(0.74)
                    };
                    let chevron_w = 14. * dpi_scale;
                    self.paint_ui_text(
                        layers,
                        font,
                        if collapsed { "\u{203a}" } else { "\u{2304}" },
                        row_text_x,
                        text_y,
                        chevron_w,
                        fg.mul_alpha(0.8),
                        Align::Left,
                    )?;
                    let note = if waiting > 0 {
                        format!("{waiting} waiting")
                    } else {
                        String::new()
                    };
                    let note_w = if note.is_empty() {
                        0.
                    } else {
                        self.ui_text_width(UiFont::Small, &note) + 8. * dpi_scale
                    };
                    // The group's colour, as a dot before its name.
                    let group_color = self
                        .tab_groups
                        .borrow()
                        .groups()
                        .get(group_idx)
                        .map(|group| group.id.clone())
                        .and_then(|id| self.sidebar_group_color(&id));
                    let dot_w = match group_color {
                        Some(color) => {
                            let d = (7. * dpi_scale).round();
                            let line_h = self.ui_line_height(font);
                            self.sidebar_rounded_fill(
                                layers,
                                0,
                                euclid::rect(
                                    row_text_x + chevron_w,
                                    text_y + (line_h - d) * 0.5,
                                    d,
                                    d,
                                ),
                                d * 0.5,
                                color,
                            )?;
                            d + 5. * dpi_scale
                        }
                        None => 0.,
                    };
                    let name_w = (row_text_w - chevron_w - dot_w - note_w).max(0.);
                    self.paint_ui_text(
                        layers,
                        font,
                        &name,
                        row_text_x + chevron_w + dot_w,
                        text_y,
                        name_w,
                        fg,
                        Align::Left,
                    )?;
                    if !note.is_empty() && row_text_w > chevron_w + dot_w + note_w {
                        self.paint_ui_text(
                            layers,
                            UiFont::Small,
                            &note,
                            row_text_x + chevron_w + dot_w + name_w,
                            text_y,
                            note_w,
                            sb.attention,
                            Align::Right,
                        )?;
                    }
                    self.ui_items.push(UIItem {
                        x: row_content_x as usize,
                        y: y as usize,
                        width: row_content_w.max(0.) as usize,
                        height: row_height,
                        item_type: header_type,
                    });
                    // × removes the group; its tabs stay, in the group above.
                    // Only on a hovered header, so a stray click on a quiet
                    // header's right end still just folds it.
                    if can_delete && header_hovered {
                        let line_h = self.ui_line_height(font);
                        let side = delete_geometry.side.min(line_h + 6. * dpi_scale);
                        let button_x = delete_x
                            + delete_geometry.button_dx
                            + (delete_geometry.side - side) * 0.5;
                        let button_y = text_y + (line_h - side) * 0.5;
                        let pressed = delete_hovered && left_pressed;
                        if delete_hovered {
                            self.sidebar_rounded_fill(
                                layers,
                                1,
                                euclid::rect(button_x, button_y, side, side),
                                side * 0.38,
                                lerp_rgba(surface, active_fg, if pressed { 0.38 } else { 0.22 }),
                            )?;
                        }
                        let glyph_h = self.ui_line_height(UiFont::Regular);
                        self.paint_ui_text(
                            layers,
                            UiFont::Regular,
                            "\u{00d7}",
                            button_x,
                            button_y + (side - glyph_h) * 0.5 + if pressed { 1. } else { 0. },
                            side,
                            if delete_hovered {
                                hover_fg
                            } else {
                                inactive_fg.mul_alpha(0.7)
                            },
                            Align::Center,
                        )?;
                        self.ui_items.push(UIItem {
                            x: delete_x as usize,
                            y: y as usize,
                            width: CLOSE_ZONE_W as usize,
                            height: row_height,
                            item_type: delete_type,
                        });
                    }
                    y += row_height as f32 + GAP;
                    continue;
                }
                SidebarRow::Subagent { label } => {
                    use crate::termwindow::tgz_ui_text::{Align, UiFont};
                    let row_height = child_row_height;
                    // Under the tab's text column, with a small ring of its
                    // own that turns like the tab's.
                    let ring_side = (12. * dpi_scale).round();
                    let indent = 28. * dpi_scale + 10. * dpi_scale;
                    let ring_x = row_text_x + indent;
                    let ring_y = y + (row_height as f32 - ring_side) * 0.5;
                    let animate = self.sidebar_animation_gates().dot_pulse;
                    let phase = if animate {
                        self.schedule_sidebar_frame(next_ring_step_due());
                        ring_turn_phase(AGENT_PULSE_EPOCH.elapsed())
                    } else {
                        0.
                    };
                    self.paint_ring(
                        layers,
                        2,
                        ring_x,
                        ring_y,
                        ring_side,
                        (1.5 * dpi_scale).max(1.),
                        Some(lerp_rgba(surface, active_fg, 0.20)),
                        &[(sb.ring.b, phase, 0.30)],
                    )?;
                    let label_x = ring_x + ring_side + 8. * dpi_scale;
                    let label_w = (row_text_x + row_text_w - label_x).max(0.);
                    let line_h = self.ui_line_height(UiFont::Small);
                    self.paint_ui_text(
                        layers,
                        UiFont::Small,
                        &label,
                        label_x,
                        y + (row_height as f32 - line_h) * 0.5,
                        label_w,
                        inactive_fg.mul_alpha(0.70),
                        Align::Left,
                    )?;
                    y += row_height as f32 + GAP;
                    continue;
                }
                SidebarRow::Pane {
                    pane_id,
                    active,
                    label,
                    is_remote,
                    agent,
                } => {
                    let row_height = child_row_height;
                    let row_type = UIItemType::SidebarPaneRow { pane_id };
                    let close_type = UIItemType::SidebarPaneClose { pane_id };
                    let row_hovered = hovered_item.as_ref() == Some(&row_type);
                    let close_hovered = hovered_item.as_ref() == Some(&close_type);
                    let row_pressed = left_pressed
                        && row_hovered
                        && self.pressed_ui_item.as_ref() == Some(&row_type);
                    let close_pressed = left_pressed
                        && close_hovered
                        && self.pressed_ui_item.as_ref() == Some(&close_type);
                    // Child rows sit a step in from their tab so the hierarchy
                    // reads without needing tree lines.
                    let indent = PANE_ROW_INDENT;
                    let row_x = item_x + indent;
                    let row_w = (item_w - indent).max(1.);
                    // A pane row wears its tab's colour, as the tab row does.
                    let tinted = Mux::get()
                        .resolve_pane_id(pane_id)
                        .and_then(|(_, _, tab)| self.sidebar_tab_row_colors(tab).bg);
                    let (surface, active_fill, pressed_fill, hover_fill) = match tinted {
                        Some(tint) => {
                            let tint = opaque(tint);
                            (
                                opaque(lerp_rgba(surface, tint, TAB_TINT_REST)),
                                opaque(lerp_rgba(surface, tint, TAB_TINT_ACTIVE)),
                                opaque(lerp_rgba(surface, tint, TAB_TINT_PRESSED)),
                                opaque(lerp_rgba(surface, tint, TAB_TINT_HOVER)),
                            )
                        }
                        None => (surface, active_fill, pressed_fill, hover_fill),
                    };
                    let row_bg = if active {
                        active_fill
                    } else if row_pressed {
                        pressed_fill
                    } else if row_hovered || close_hovered {
                        hover_fill
                    } else {
                        surface
                    };
                    let row_offset = if row_pressed { 1. } else { 0. };
                    // Same three treatments the tab row draws, on the indented
                    // rect: with the tab row speaking for one pane only, this is
                    // the only place that can say *which* pane of a split is
                    // working, waiting or just finished.
                    let anim = agent
                        .as_ref()
                        .map(|state| self.agent_row_animation(pane_id, &state.status))
                        .unwrap_or_else(AgentRowAnimation::still);
                    let row_rect = euclid::rect(row_x, y + row_offset, row_w, row_height as f32);
                    let row_filled = active || row_hovered || close_hovered || tinted.is_some();
                    let (active_fg, inactive_fg, hover_fg) = match tinted {
                        Some(_) => {
                            let ground = opaque(row_bg);
                            (
                                crate::termwindow::tgz_tab_colors::auto_text(ground, active_fg),
                                crate::termwindow::tgz_tab_colors::auto_text(ground, inactive_fg),
                                crate::termwindow::tgz_tab_colors::auto_text(ground, hover_fg),
                            )
                        }
                        None => (active_fg, inactive_fg, hover_fg),
                    };
                    // The ring painters punch their own interior back out, so
                    // they need an opaque colour to punch with.
                    let ring_behind = if row_filled {
                        row_bg
                    } else if anim.spin.is_some() {
                        sb.working_fill
                    } else {
                        surface
                    };
                    let treatment = anim.ring_treatment();
                    // A working pane is marked by its status dot, as a tab is
                    // by its ring: no outline runs around the row.
                    {
                        if row_filled {
                            self.sidebar_rounded_fill(layers, 1, row_rect, tab_row_radius, row_bg)?;
                        }
                        match treatment {
                            AgentRowRing::Waiting => self.paint_agent_waiting_glow(
                                layers,
                                1,
                                row_rect,
                                ring_radius,
                                sb.ring,
                                ring_behind,
                                hairline,
                            )?,
                            AgentRowRing::Resolve(intensity) => self.paint_agent_resolve_ring(
                                layers,
                                1,
                                row_rect,
                                ring_radius,
                                sb.ring,
                                ring_behind,
                                hairline,
                                intensity,
                            )?,
                            AgentRowRing::None | AgentRowRing::Spin(_) => {}
                        }
                    }
                    // The rail runs where the ring does, so it reads as a
                    // detached dot the ring keeps sliding past; the spinning
                    // ring already marks the row.
                    if active && anim.spin.is_none() {
                        let rail_h = (row_height as f32 * 0.45).max(cell_height as f32 * 0.5);
                        let rail_y = y + row_offset + (row_height as f32 - rail_h) * 0.5;
                        let rail_x = match self.config.sidebar_position {
                            SidebarPosition::Left => row_x + 2.,
                            SidebarPosition::Right => row_x + row_w - ACTIVE_RAIL_W - 2.,
                        };
                        self.sidebar_rounded_fill(
                            layers,
                            2,
                            euclid::rect(rail_x, rail_y, ACTIVE_RAIL_W, rail_h),
                            ACTIVE_RAIL_W * 0.5,
                            accent,
                        )?;
                    }

                    // A pane on another host next to a local one is the whole
                    // point of the force-local launch, so say so rather than
                    // leaving two identical-looking rows.
                    let label = if is_remote {
                        format!("{} (remote)", label)
                    } else {
                        label
                    };
                    // The dot takes a column of its own rather than sharing the
                    // gap the rail sits in, so it can never land on the rail.
                    let badge = agent
                        .as_ref()
                        .filter(|_| anim.shows_status_dot() || anim.spin.is_some())
                        .map(|state| {
                            let size = sidebar_status_dot_size(cell_height as f32);
                            let dot_base = if active {
                                accent
                            } else {
                                inactive_fg.mul_alpha(0.58)
                            };
                            let dot_waiting = if self.agent_waits_unseen(pane_id, &state.status) {
                                sb.ring.waiting
                            } else {
                                dot_base
                            };
                            let color = agent_status_dot_accent(
                                &state.status,
                                dot_base,
                                row_bg,
                                self.agent_dot_pulse(state),
                                sb.ring.pulse,
                                dot_waiting,
                            );
                            (size, color)
                        });
                    let badge_w = badge
                        .map(|_| sidebar_agent_badge_w(cell_height as f32))
                        .unwrap_or(0.);
                    let label_x = row_content_x + indent + PAD_X + ACTIVE_TEXT_GAP + badge_w;
                    let label_w = (row_content_w
                        - indent
                        - PAD_X * 2.
                        - ACTIVE_TEXT_GAP
                        - badge_w
                        - close_reserve)
                        .max(0.);
                    if let Some((size, color)) = badge {
                        let badge_x = row_content_x + indent + PAD_X + ACTIVE_TEXT_GAP;
                        let badge_y = y + row_offset + (row_height as f32 - size) * 0.5;
                        self.sidebar_pill_fill(
                            layers,
                            2,
                            euclid::rect(badge_x, badge_y, size, size),
                            size * 0.5,
                            color,
                        )?;
                    }
                    // Session titles are sentences, not command names, so say
                    // when one is cut instead of letting `render_text` drop the
                    // tail silently.
                    let label =
                        truncate_with_ellipsis(&label, chrome_text_cols(label_w, cell_width));
                    render_text(
                        self,
                        layers,
                        &label,
                        &CellAttributes::default(),
                        label_x,
                        y + row_offset + (row_height as f32 - cell_height as f32) * 0.5,
                        label_w,
                        if active || row_hovered || close_hovered {
                            inactive_fg
                        } else {
                            inactive_fg.mul_alpha(0.66)
                        },
                        row_bg,
                    )?;
                    self.ui_items.push(UIItem {
                        x: (row_content_x + indent) as usize,
                        y: y as usize,
                        width: (row_content_w - indent - CLOSE_ZONE_W).max(0.) as usize,
                        height: row_height,
                        item_type: row_type,
                    });

                    let close_x = row_content_x + row_content_w - CLOSE_ZONE_W;
                    let close_geometry = sidebar_close_geometry(
                        cell_width as f32,
                        cell_height as f32,
                        row_height as f32,
                        close_inset,
                    );
                    let close_press_offset = if close_pressed { 1. } else { 0. };
                    // The same button the tab row draws. It has to come after
                    // the ring painters above, which punch their own interior
                    // back out on this layer and would erase it.
                    if close_hovered {
                        self.sidebar_rounded_fill(
                            layers,
                            1,
                            euclid::rect(
                                close_x + close_geometry.button_dx,
                                y + row_offset
                                    + (row_height as f32 - close_geometry.side) * 0.5
                                    + close_press_offset,
                                close_geometry.side,
                                close_geometry.side,
                            ),
                            close_geometry.side * 0.38,
                            if close_pressed {
                                lerp_rgba(surface, active_fg, 0.38)
                            } else {
                                lerp_rgba(surface, active_fg, 0.22)
                            },
                        )?;
                    }
                    // The glyph shows on row hover too, but the button only on
                    // its own: crossing a pane row should not look like an armed
                    // close button. A persistent × would crowd the indent.
                    if row_hovered || close_hovered {
                        render_text(
                            self,
                            layers,
                            "×",
                            &CellAttributes::default(),
                            close_x + close_geometry.glyph_dx,
                            y + row_offset
                                + (row_height as f32 - cell_height as f32) * 0.5
                                + close_press_offset,
                            cell_width as f32,
                            if close_hovered {
                                hover_fg
                            } else {
                                inactive_fg.mul_alpha(0.70)
                            },
                            LinearRgba::default(),
                        )?;
                    }
                    self.ui_items.push(UIItem {
                        x: close_x as usize,
                        y: y as usize,
                        width: CLOSE_ZONE_W as usize,
                        height: row_height,
                        item_type: close_type,
                    });

                    y += row_height as f32 + GAP;
                    continue;
                }
            };
            let row_height = tab_row_height;
            let tab_type = UIItemType::SidebarTab { tab_idx, active };
            let close_type = UIItemType::SidebarCloseTab(tab_idx);
            let tab_hovered = hovered_item.as_ref() == Some(&tab_type);
            let close_hovered = hovered_item.as_ref() == Some(&close_type);
            let tab_dragging = matches!(
                self.dragging.as_ref().map(|(item, _)| &item.item_type),
                Some(UIItemType::SidebarTab {
                    tab_idx: drag_idx,
                    ..
                }) if *drag_idx == tab_idx
            );
            let tab_pressed =
                left_pressed && tab_hovered && self.pressed_ui_item.as_ref() == Some(&tab_type);
            let close_pressed =
                left_pressed && close_hovered && self.pressed_ui_item.as_ref() == Some(&close_type);
            // A colour of the tab's own or its group's tints every fill of
            // this row; text and status colours are then re-picked against
            // it below. Untouched rows keep the theme's values exactly.
            let row_colors = row_tab_ids
                .get(tab_idx)
                .map(|tab| self.sidebar_tab_row_colors(*tab))
                .filter(|colors| colors.bg.is_some() || colors.fg.is_some());
            let tinted = row_colors.as_ref().and_then(|colors| colors.bg);
            let (surface, active_fill, pressed_fill, hover_fill) = match tinted {
                Some(tint) => {
                    let tint = opaque(tint);
                    (
                        opaque(lerp_rgba(surface, tint, TAB_TINT_REST)),
                        opaque(lerp_rgba(surface, tint, TAB_TINT_ACTIVE)),
                        opaque(lerp_rgba(surface, tint, TAB_TINT_PRESSED)),
                        opaque(lerp_rgba(surface, tint, TAB_TINT_HOVER)),
                    )
                }
                None => (surface, active_fill, pressed_fill, hover_fill),
            };
            let row_bg = if tab_dragging {
                lerp_rgba(surface, active_fg, 0.20)
            } else if active {
                active_fill
            } else if tab_pressed {
                pressed_fill
            } else if tab_hovered || close_hovered {
                hover_fill
            } else {
                surface
            };
            let drop_flash_alpha = drop_flash
                .filter(|(flash_idx, _)| *flash_idx == tab_idx)
                .map(|(_, alpha)| alpha)
                .unwrap_or(0.);
            let row_offset = if tab_dragging {
                -2.
            } else if tab_pressed {
                1.
            } else {
                0.
            };
            let agent_row = self.sidebar_agent_row_for_tab_idx(tab_idx);
            let anim = agent_row
                .as_ref()
                .map(|(pane_id, state)| self.agent_row_animation(*pane_id, &state.status))
                .unwrap_or_else(AgentRowAnimation::still);
            let agent_pane_id = agent_row.as_ref().map(|(pane_id, _)| *pane_id);
            let agent = agent_row.map(|(_, state)| state);
            // Waiting on you: the amber ring until you have seen it or it has
            // waited `waiting_settle_after_ms`; then the grey "ready" look.
            let agent_waits_unseen = agent_pane_id
                .zip(agent.as_ref())
                .is_some_and(|(pane_id, state)| self.agent_waits_unseen(pane_id, &state.status));
            let slide_x = anim.slide_x();
            // Scales whatever alpha the colour already carried, so a settled row
            // (`enter == 1.0`) is bit-identical to what it was before.
            let fade = |color: LinearRgba| color.mul_alpha(anim.enter);
            let row_rect =
                euclid::rect(item_x + slide_x, y + row_offset, item_w, row_height as f32);
            let row_filled =
                active || tab_hovered || close_hovered || tab_dragging || tinted.is_some();
            // What text and status colours on this row are measured against.
            let row_ground = opaque(row_bg);
            let (active_fg, inactive_fg, hover_fg) = match row_colors.as_ref() {
                Some(crate::termwindow::tgz_tab_colors::RowColors { fg: Some(fg), .. }) => {
                    (opaque(*fg), opaque(*fg), opaque(*fg))
                }
                Some(_) => (
                    crate::termwindow::tgz_tab_colors::auto_text(row_ground, active_fg),
                    crate::termwindow::tgz_tab_colors::auto_text(row_ground, inactive_fg),
                    crate::termwindow::tgz_tab_colors::auto_text(row_ground, hover_fg),
                ),
                None => (active_fg, inactive_fg, hover_fg),
            };
            // Status colours that must stay visible on a tinted row.
            let readable = |color: LinearRgba| match tinted {
                Some(_) => crate::termwindow::tgz_tab_colors::readable_on(
                    color,
                    row_ground,
                    TAB_TINT_STATUS_CONTRAST,
                ),
                None => color,
            };
            // The ring painters punch their own interior back out, so they need
            // an opaque colour to punch with; only the flat fills and the text
            // ride the enter fade.
            let ring_behind = if row_filled {
                row_bg
            } else if anim.spin.is_some() {
                sb.working_fill
            } else {
                surface
            };
            let row_bg = fade(row_bg);
            let treatment = anim.ring_treatment();
            if active && !tab_dragging {
                // The tab you are in: its fill plus a one-pixel edge a step
                // lighter, so it stands out without adding a hue next to the
                // amber of a waiting agent.
                self.sidebar_bordered_fill(
                    layers,
                    1,
                    row_rect,
                    tab_row_radius,
                    dpi_scale.max(1.),
                    row_bg,
                    fade(match tinted {
                        Some(_) => lerp_rgba(active_fill, active_fg, ACTIVE_ROW_EDGE_MIX),
                        None => lerp_rgba(active_fill, sb.text_idle, ACTIVE_ROW_EDGE_MIX),
                    }),
                )?;
            } else if row_filled {
                self.sidebar_rounded_fill(layers, 1, row_rect, tab_row_radius, row_bg)?;
            }
            // On a tab row only the round ring carries status: no outline
            // runs around the row, not even the one-shot of a finished turn.
            let _ = (ring_behind, hairline);
            if drop_flash_alpha > 0. {
                let flash_x = match self.config.sidebar_position {
                    SidebarPosition::Left => item_x + 2.,
                    SidebarPosition::Right => item_x + item_w - ACTIVE_RAIL_W - 2.,
                };
                self.filled_rectangle(
                    layers,
                    2,
                    euclid::rect(flash_x, y + 4., ACTIVE_RAIL_W, row_height as f32 - 8.),
                    active_fg.mul_alpha(0.18 * drop_flash_alpha),
                )?;
            }

            // Split tabs get a chevron that shows or hides their pane rows.
            // Single-pane tabs keep the layout they always had — there is
            // nothing to expand, so nothing is drawn and nothing shifts.
            let expand_type = UIItemType::SidebarTabExpand { tab_idx };
            let expand_hovered = hovered_item.as_ref() == Some(&expand_type);
            // One composition for the whole row: the title's origin *and* its
            // width both step past the chevron and the status dot. Deriving
            // only the width from them is what painted the leading "N: " index
            // on top of the chevron and the dot.
            use crate::termwindow::tgz_ui_text::{Align, UiFont};
            // One composition for the whole row: chevron (split tabs only),
            // ring, then two lines of text that give way to Copy and close.
            let chevron_x = row_text_x;
            let chevron_w = if pane_count > 1 {
                cell_width as f32 + CHEVRON_GAP
            } else {
                0.
            };
            // Whole pixels and an even side: the ring is a sprite and the
            // number is centred on it, so half a pixel either way shows.
            let ring_side =
                ((28. * dpi_scale).min(row_height as f32 - 8.).max(8.) * 0.5).round() * 2.;
            let ring_x = (row_text_x + chevron_w + slide_x).round();
            let ring_y = (y + row_offset + (row_height as f32 - ring_side) * 0.5).round();
            // In a narrow sidebar the title comes first: a tab with no agent
            // gives up its prompt mark, and Copy goes before the title does.
            let narrow = row_text_w - chevron_w < 150. * dpi_scale;
            let show_mark = agent.is_some() || !narrow;
            let mark_w = if show_mark {
                ring_side + 10. * dpi_scale
            } else {
                0.
            };
            let title_x = row_text_x + chevron_w + mark_w;
            let avail_w = (row_text_x + row_text_w - title_x).max(0.);
            // Decided before the title is painted, and always — a zone that
            // appeared on hover would reflow the title under the pointer.
            let copy_type = UIItemType::SidebarTabCopy { tab_idx };
            let copy_hovered = hovered_item.as_ref() == Some(&copy_type);
            let copy_pressed =
                left_pressed && copy_hovered && self.pressed_ui_item.as_ref() == Some(&copy_type);
            let copy_w = if avail_w >= CLOSE_ZONE_W + 64. * dpi_scale {
                sidebar_tab_copy_zone_w(avail_w, cell_width as f32)
            } else {
                0.
            };
            let title_w = (avail_w - copy_w).max(0.);
            if pane_count > 1 {
                render_text(
                    self,
                    layers,
                    if expanded { "⌄" } else { "›" },
                    &CellAttributes::default(),
                    chevron_x + slide_x,
                    y + row_offset + (row_height as f32 - cell_height as f32) * 0.5,
                    cell_width as f32,
                    if expand_hovered {
                        fade(hover_fg)
                    } else {
                        fade(inactive_fg.mul_alpha(0.70))
                    },
                    row_bg,
                )?;
            }

            let lit = active || tab_hovered || close_hovered || copy_hovered;
            let (herd_name, context_percent) = match (agent.as_ref(), agent_pane_id) {
                (Some(state), Some(pane_id)) => {
                    self.sidebar_herd_tab_info(pane_id, state.kind.label())
                }
                _ => (None, None),
            };
            let ring_stroke_px = (2.5 * dpi_scale).max(2.);
            let ring_track = fade(match tinted {
                // The track is the row's own colour a step toward its text,
                // so it reads on any tint.
                Some(_) => lerp_rgba(row_ground, active_fg, 0.25),
                None => self
                    .user_chrome_color(|c| c.ring_track)
                    .unwrap_or_else(|| lerp_rgba(surface, active_fg, 0.20)),
            });
            let ring_running = readable(
                self.user_chrome_color(|c| c.ring_running)
                    .unwrap_or(sb.ring.b),
            );
            let ring_waiting = readable(
                self.user_chrome_color(|c| c.ring_waiting)
                    .unwrap_or(sb.attention),
            );
            match agent.as_ref() {
                Some(state) => {
                    let waiting = agent_waits_unseen;
                    let running =
                        matches!(state.status, AgentStatus::Running | AgentStatus::Streaming);
                    let (track, arcs) = if waiting {
                        // Blocked on you: the whole ring in the attention
                        // colour, breathing while animation is allowed. The
                        // colour is blended, not made translucent, so the
                        // ring stays one clean line.
                        let pulse = self
                            .agent_waiting_breathe(state)
                            .unwrap_or(1.)
                            .clamp(0., 1.);
                        let color = lerp_rgba(ring_track, ring_waiting, 0.35 + 0.65 * pulse);
                        (None, vec![(fade(color), 0., 1.)])
                    } else if running && anim.spin.is_some() {
                        // The one thing that moves on a running row: an arc
                        // in one colour.
                        self.schedule_sidebar_frame(next_ring_step_due());
                        let phase = ring_turn_phase(AGENT_PULSE_EPOCH.elapsed());
                        (Some(ring_track), vec![(fade(ring_running), phase, 0.30)])
                    } else if running {
                        // Held still (animation off, or reduced motion): the
                        // whole ring in the running colour, so running still
                        // reads apart from waiting by colour alone.
                        (None, vec![(fade(ring_running), 0., 1.)])
                    } else {
                        (Some(ring_track), vec![])
                    };
                    self.paint_ring(
                        layers,
                        2,
                        ring_x,
                        ring_y,
                        ring_side,
                        ring_stroke_px,
                        track,
                        &arcs,
                    )?;
                    if let Some(percent) = context_percent {
                        self.paint_ui_text_centered(
                            layers,
                            UiFont::Micro,
                            &percent.to_string(),
                            ring_x + ring_side * 0.5,
                            ring_y + ring_side * 0.5,
                            fade(if waiting { ring_waiting } else { inactive_fg }),
                        )?;
                    }
                }
                None if !show_mark => {}
                None => {
                    // No agent: a prompt mark where the ring would be.
                    self.paint_ui_text_centered(
                        layers,
                        UiFont::Small,
                        ">_",
                        ring_x + ring_side * 0.5,
                        ring_y + ring_side * 0.5,
                        fade(inactive_fg.mul_alpha(0.55)),
                    )?;
                }
            }

            // Line 1 says what the tab is doing, line 2 who is doing it and
            // in what state. A tab with no agent keeps its title and puts
            // branch and folder below.
            let kind_label = agent.as_ref().map(|state| state.kind.label());
            let status_label = agent.as_ref().and_then(|state| match state.status {
                AgentStatus::Unknown => None,
                AgentStatus::WaitingForInput if !agent_waits_unseen => Some("ready"),
                _ => Some(state.status.label()),
            });
            let (line2, line2_right) = tab_subtitle(
                kind_label.as_deref().map(|kind| (kind, status_label)),
                &metadata,
                branch.as_deref(),
            );
            // The branch reads as one: the Powerline branch mark before it,
            // from the bundled Symbols Nerd Font.
            let line2_right = line2_right.map(|right| {
                if branch.as_deref() == Some(right.as_str()) {
                    format!("{SIDEBAR_BRANCH_GLYPH} {right}")
                } else {
                    right
                }
            });
            let cold_idle = agent_pane_id
                .zip(agent.as_ref())
                .and_then(|(pane_id, state)| self.agent_cache_cold(pane_id, &state.status));
            let (line2, line2_right) = match cold_idle {
                Some(idle) => with_cold_marker(line2, line2_right, idle),
                None => (line2, line2_right),
            };
            let line1 = match agent.as_ref() {
                Some(_) => herd_name.unwrap_or(title),
                None => title,
            };
            let line1_h = self.ui_line_height(UiFont::Medium);
            let line2_h = self.ui_line_height(UiFont::Small);
            let show_line2 = !(line2.is_empty() && line2_right.is_none())
                && row_height as f32 >= line1_h + line2_h + 2.;
            let block_h = if show_line2 {
                line1_h + line2_h
            } else {
                line1_h
            };
            let text_top = y + row_offset + (row_height as f32 - block_h) * 0.5;
            self.paint_ui_text(
                layers,
                UiFont::Medium,
                &line1,
                title_x + slide_x,
                text_top,
                title_w,
                fade(if lit {
                    active_fg
                } else {
                    inactive_fg.mul_alpha(0.86)
                }),
                Align::Left,
            )?;
            if show_line2 {
                // Opaque enough to read at 4.5:1 on the active fill.
                let meta_fg = if lit {
                    inactive_fg.mul_alpha(0.88)
                } else {
                    inactive_fg.mul_alpha(0.78)
                };
                // The branch takes the right, at most a little under half the
                // width; the state gets what is left.
                let gap = 8. * dpi_scale;
                let right_w = line2_right.as_deref().map_or(0., |right| {
                    self.ui_text_width(UiFont::Small, right).min(title_w * 0.45)
                });
                if let Some(right) = line2_right.as_deref() {
                    self.paint_ui_text(
                        layers,
                        UiFont::Small,
                        right,
                        title_x + slide_x + title_w - right_w,
                        text_top + line1_h,
                        right_w,
                        fade(meta_fg),
                        Align::Right,
                    )?;
                }
                let left_w = if right_w > 0. {
                    (title_w - right_w - gap).max(0.)
                } else {
                    title_w
                };
                self.paint_ui_text(
                    layers,
                    UiFont::Small,
                    &line2,
                    title_x + slide_x,
                    text_top + line1_h,
                    left_w,
                    fade(if agent_waits_unseen {
                        readable(sb.attention)
                    } else {
                        meta_fg
                    }),
                    Align::Left,
                )?;
            }
            self.ui_items.push(UIItem {
                x: row_content_x as usize,
                y: y as usize,
                width: (row_content_w - CLOSE_ZONE_W - copy_w).max(0.) as usize,
                height: row_height,
                item_type: tab_type,
            });
            // Pushed after the tab row so hit-testing, which takes the last
            // matching item, resolves clicks on the chevron to the chevron and
            // not to the tab underneath it.
            if pane_count > 1 {
                self.ui_items.push(UIItem {
                    x: chevron_x as usize,
                    y: y as usize,
                    width: chevron_w as usize,
                    height: row_height,
                    item_type: expand_type,
                });
            }

            let close_x = row_content_x + row_content_w - CLOSE_ZONE_W;
            let copy_x = close_x - copy_w;
            // The row's own controls are drawn on the active row and on the
            // row under the pointer only: a bordered Copy and a × on every
            // row made the list a grid of buttons with titles squeezed
            // between them. Their zones stay reserved and clickable on every
            // row, so the title never reflows and the pointer finds them
            // from any direction.
            // Copy and close are on every row: the tab you want to copy from
            // or close is often not the one you are looking at. They are
            // quieter on rows that are neither active nor under the pointer.
            let row_lit = active || tab_hovered || close_hovered || copy_hovered || expand_hovered;
            let show_row_controls = true;
            if show_row_controls {
                let close_bg = if close_pressed {
                    lerp_rgba(surface, active_fg, 0.38)
                } else if close_hovered {
                    lerp_rgba(surface, active_fg, 0.22)
                } else {
                    row_bg
                };
                let close_geometry = sidebar_close_geometry(
                    cell_width as f32,
                    cell_height as f32,
                    row_height as f32,
                    close_inset,
                );
                let close_glyph_offset = if close_pressed { 1. } else { 0. };
                if close_hovered {
                    self.sidebar_rounded_fill(
                        layers,
                        1,
                        euclid::rect(
                            close_x + close_geometry.button_dx,
                            y + row_offset
                                + (row_height as f32 - close_geometry.side) * 0.5
                                + close_glyph_offset,
                            close_geometry.side,
                            close_geometry.side,
                        ),
                        close_geometry.side * 0.38,
                        close_bg,
                    )?;
                }
                let close_h = self.ui_line_height(UiFont::Regular);
                self.paint_ui_text(
                    layers,
                    UiFont::Regular,
                    "\u{00d7}",
                    close_x + close_geometry.button_dx,
                    y + row_offset + (row_height as f32 - close_h) * 0.5 + close_glyph_offset,
                    close_geometry.side,
                    if close_hovered {
                        hover_fg
                    } else if active {
                        active_fg
                    } else if row_lit {
                        inactive_fg.mul_alpha(0.78)
                    } else {
                        inactive_fg.mul_alpha(0.45)
                    },
                    Align::Center,
                )?;
            }
            self.ui_items.push(UIItem {
                x: close_x as usize,
                y: y as usize,
                width: CLOSE_ZONE_W as usize,
                height: row_height,
                item_type: close_type,
            });

            // Copy, left of the close button, which keeps the far right where
            // muscle memory expects it. Shown with the close button; the zone
            // and its hit box are there on every row.
            if copy_w > 0. {
                if show_row_controls || self.copy_check_for_tab_idx(tab_idx).is_some() {
                    // Same size as the close control, centred in its own zone
                    // rather than right-aligned in it.
                    let copy_geometry = sidebar_tab_copy_geometry(
                        cell_width as f32,
                        cell_height as f32,
                        row_height as f32,
                        copy_w,
                    );
                    let copy_glyph_offset = if copy_pressed { 1. } else { 0. };
                    // A plain icon, like the close control beside it: a soft
                    // disc appears under the pointer, nothing is boxed at rest.
                    let box_x = copy_x + copy_geometry.button_dx;
                    let box_y = y
                        + row_offset
                        + (row_height as f32 - copy_geometry.side) * 0.5
                        + copy_glyph_offset;
                    if copy_hovered || copy_pressed {
                        self.sidebar_rounded_fill(
                            layers,
                            1,
                            euclid::rect(box_x, box_y, copy_geometry.side, copy_geometry.side),
                            copy_geometry.side * 0.38,
                            lerp_rgba(surface, active_fg, if copy_pressed { 0.38 } else { 0.22 }),
                        )?;
                    }
                    let copy_fg = if copy_hovered {
                        hover_fg
                    } else if active {
                        active_fg
                    } else if row_lit {
                        lerp_rgba(inactive_fg, active_fg, 0.35)
                    } else {
                        inactive_fg.mul_alpha(0.45)
                    };
                    // Right after a copy the glyph gives way to a checkmark in
                    // the same colour, which draws itself in and fades back.
                    let check = self.copy_check_for_tab_idx(tab_idx);
                    // One or the other, never both: the icon comes back
                    // only once the check is gone.
                    let icon_alpha = match check {
                        Some(frame) if frame.check_alpha > 0. => 0.,
                        Some(frame) => frame.icon_alpha,
                        None => 1.,
                    };
                    if icon_alpha > 0. {
                        let icon_h = self.ui_line_height(UiFont::Regular);
                        self.paint_ui_text(
                            layers,
                            UiFont::Regular,
                            SIDEBAR_COPY_GLYPH,
                            box_x,
                            box_y + (copy_geometry.side - icon_h) * 0.5,
                            copy_geometry.side,
                            copy_fg.mul_alpha(icon_alpha),
                            Align::Center,
                        )?;
                    }
                    if let Some(frame) = check.filter(|frame| frame.check_alpha > 0.) {
                        self.paint_copy_check(
                            layers,
                            copy_x + copy_geometry.button_dx,
                            y + row_offset
                                + (row_height as f32 - copy_geometry.side) * 0.5
                                + copy_glyph_offset,
                            copy_geometry.side,
                            frame.draw,
                            copy_fg.mul_alpha(frame.check_alpha),
                        )?;
                    }
                }
                self.ui_items.push(UIItem {
                    x: copy_x as usize,
                    y: y as usize,
                    width: copy_w as usize,
                    height: row_height,
                    item_type: copy_type,
                });
            }

            y += row_height as f32 + GAP;
        }

        if self.config.sidebar_scroll_bar && list_scrolls && tab_list_height > 0. {
            let geometry = self
                .sidebar_scroll_geometry()
                .unwrap_or(SidebarScrollGeometry {
                    track_y: tab_list_top,
                    track_h: tab_list_height,
                    thumb_y: tab_list_top,
                    thumb_h: tab_list_height,
                    max_offset: 0,
                });
            let thumb_hit_y = geometry.thumb_y.round().max(0.) as usize;
            let thumb_hit_h = geometry.thumb_h.round().max(1.) as usize;
            self.sidebar_pill_fill(
                layers,
                2,
                euclid::rect(
                    sidebar_scrollbar_x,
                    geometry.thumb_y,
                    SIDEBAR_SCROLLBAR_W,
                    geometry.thumb_h,
                ),
                SIDEBAR_SCROLLBAR_W * 0.5,
                inactive_fg.mul_alpha(0.42),
            )?;
            self.ui_items.push(UIItem {
                x: (sidebar_scrollbar_x - 8.).max(0.) as usize,
                y: geometry.track_y.round().max(0.) as usize,
                width: (SIDEBAR_SCROLLBAR_W + 16.) as usize,
                height: geometry.track_h.round().max(1.) as usize,
                item_type: UIItemType::SidebarScrollTrack,
            });
            self.ui_items.push(UIItem {
                x: (sidebar_scrollbar_x - 8.).max(0.) as usize,
                y: thumb_hit_y,
                width: (SIDEBAR_SCROLLBAR_W + 16.) as usize,
                height: thumb_hit_h,
                item_type: UIItemType::SidebarScrollThumb,
            });
        }

        // The footer: rows of buttons, bottom-anchored. Which buttons, in
        // which rows, is data (`tgz_footer`): the default, the user's dragged
        // arrangement, or `sidebar_footer` from Lua. The same rows decide the
        // paint, the hit boxes and the row count, so they cannot drift apart.
        self.set_ui_area(crate::termwindow::tgz_ui_text::UiArea::Buttons);
        let footer_rows = self.sidebar_footer_visible_rows();
        let footer_radius = RADIUS * dpi_scale;
        let footer_stride = row_height as f32 + GAP;
        let footer_top_y = new_tab_y - (footer_rows.len() as f32 - 1.) * footer_stride;
        let footer_weights = self.sidebar_footer_effective_weights();
        let mut painted_slots: Vec<tgz_footer::PaintedSlot> = Vec::new();

        // One footer segment that opens something: the bordered fill and its
        // hit box. Returns what its content is drawn with: `(background, text
        // colour, pressed offset, hovered)`.
        let paint_create_segment = |this: &mut Self,
                                    layers: &mut TripleLayerQuadAllocator,
                                    item_type: UIItemType,
                                    (x, w): (f32, f32),
                                    create_y: f32|
         -> anyhow::Result<(LinearRgba, LinearRgba, f32, bool)> {
            let hovered = hovered_item.as_ref() == Some(&item_type);
            let pressed =
                hovered && left_pressed && this.pressed_ui_item.as_ref() == Some(&item_type);
            let bg = if pressed {
                pressed_fill
            } else if hovered {
                hover_fill
            } else {
                search_fill
            };
            let offset = if pressed { 1. } else { 0. };
            this.sidebar_bordered_fill(
                layers,
                1,
                euclid::rect(x, create_y + offset, w, row_height as f32),
                footer_radius.min(w * 0.5),
                dpi_scale.max(1.),
                bg,
                sb.row_border,
            )?;
            this.ui_items.push(UIItem {
                x: x as usize,
                y: create_y as usize,
                width: w as usize,
                height: row_height,
                item_type,
            });
            let fg = if hovered {
                hover_fg
            } else {
                inactive_fg.mul_alpha(0.86)
            };
            Ok((bg, fg, offset, hovered))
        };
        let text_inset_y = (row_height as f32 - cell_height as f32) * 0.5;

        for (row_idx, row) in footer_rows.iter().enumerate() {
            let row_y = footer_top_y + row_idx as f32 * footer_stride;
            let slots = tgz_footer::footer_row_layout_weighted(
                item_x,
                item_w,
                row_height as f32,
                GAP,
                row,
                &footer_weights,
            );
            let labelled = tgz_footer::toggles_labelled(
                &slots,
                cell_width as f32,
                FOOTER_SEGMENT_PAD * 2. + ACTION_ICON_GAP,
            );
            for slot in &slots {
                let (x, w) = (slot.x, slot.w);
                painted_slots.push(tgz_footer::PaintedSlot {
                    item: slot.item,
                    row: row_idx,
                    x,
                    y: row_y,
                    w,
                    h: row_height as f32,
                });
                let rect = (x, row_y, w, row_height as f32);
                let toggle_label = if labelled {
                    tgz_footer::toggle_label(slot.item)
                } else {
                    None
                };
                match slot.item {
                    SidebarFooterItem::Worktree => {
                        let on = self.file_tree_shown();
                        paint_square_toggle(
                            self,
                            layers,
                            (
                                UIItemType::SidebarWorktreeButton,
                                SIDEBAR_WORKTREE_GLYPH,
                                on,
                            ),
                            rect,
                            footer_radius,
                            (x, w),
                            toggle_label,
                        )?;
                    }
                    SidebarFooterItem::Changes => {
                        paint_changes_button(
                            self,
                            layers,
                            rect,
                            footer_radius,
                            (x, w),
                            toggle_label,
                        )?;
                    }
                    SidebarFooterItem::Toolbelt => {
                        paint_toolbelt_toggle(
                            self,
                            layers,
                            rect,
                            footer_radius,
                            (x, w),
                            toggle_label,
                        )?;
                    }
                    SidebarFooterItem::SecureInput => {
                        paint_secure_input_toggle(
                            self,
                            layers,
                            rect,
                            footer_radius,
                            (x, w),
                            toggle_label,
                        )?;
                    }
                    // Agent: left launches the default agent, right opens the
                    // launcher menu. The button is there even with no adapter
                    // installed: the menu still offers "Resume session".
                    // A button for one named agent looks the same and starts
                    // that agent, in a tab of its own when it says so.
                    SidebarFooterItem::Agent
                    | SidebarFooterItem::AgentLaunch(_)
                    | SidebarFooterItem::AgentTab(_) => {
                        let named = |id: &str| {
                            self.agent_launcher_entries()
                                .iter()
                                .find(|entry| entry.adapter_id == id)
                                .cloned()
                        };
                        let (item_type, launcher_entry, in_tab) = match slot.item {
                            SidebarFooterItem::AgentLaunch(id) => {
                                (UIItemType::SidebarFooterAction(slot.item), named(id), false)
                            }
                            SidebarFooterItem::AgentTab(id) => {
                                (UIItemType::SidebarFooterAction(slot.item), named(id), true)
                            }
                            _ => (
                                UIItemType::SidebarAgentLaunchButton,
                                self.agent_launcher_default(),
                                false,
                            ),
                        };
                        let (bg, fg, offset, _hovered) =
                            paint_create_segment(self, layers, item_type, (x, w), row_y)?;
                        let dot_size = sidebar_status_dot_size(cell_height as f32);
                        let label_room =
                            (w - FOOTER_SEGMENT_PAD * 2. - dot_size - ACTION_ICON_GAP).max(0.);
                        let cols = chrome_text_cols(label_room, cell_width);
                        // Widest label that actually fits, measured; none fits -> the dot
                        // alone stands for the agent.
                        let candidates: Vec<String> = match launcher_entry.as_ref() {
                            Some(entry) if in_tab => vec![
                                format!("{} tab", entry.label),
                                format!("{} tab", entry.short_label),
                                entry.short_label.clone(),
                            ],
                            Some(entry) => vec![entry.label.clone(), entry.short_label.clone()],
                            None => vec!["Agents".to_string(), "Agent".to_string()],
                        };
                        let candidates: Vec<&str> = candidates.iter().map(String::as_str).collect();
                        let label = fit_label(&candidates, cols).map(str::to_string);
                        let label_w = label.as_deref().map_or(0., |label| {
                            self.ui_text_width(
                                crate::termwindow::tgz_ui_text::UiFont::Regular,
                                label,
                            )
                        });
                        match label {
                            // The name says which agent; a dot beside it would
                            // only decorate.
                            Some(label) => {
                                render_text(
                                    self,
                                    layers,
                                    &label,
                                    &CellAttributes::default(),
                                    x + ((w - label_w) * 0.5).max(0.),
                                    row_y + text_inset_y + offset,
                                    label_w + 0.5,
                                    fg,
                                    bg,
                                )?;
                            }
                            // Too narrow for any name: the vendor's dot stands
                            // for the agent.
                            None => {
                                let dot_color = match launcher_entry.as_ref() {
                                    Some(entry) => entry.color,
                                    None => inactive_fg.mul_alpha(0.5),
                                };
                                self.sidebar_rounded_fill(
                                    layers,
                                    2,
                                    euclid::rect(
                                        x + ((w - dot_size) * 0.5).max(0.),
                                        row_y + offset + (row_height as f32 - dot_size) * 0.5,
                                        dot_size,
                                        dot_size,
                                    ),
                                    dot_size * 0.5,
                                    dot_color,
                                )?;
                            }
                        }
                    }
                    // Tab: left opens a tab, right the shell/domain picker.
                    SidebarFooterItem::NewTab => {
                        use crate::termwindow::tgz_ui_text::{Align, UiFont};
                        let (_, plain_fg, offset, hovered) = paint_create_segment(
                            self,
                            layers,
                            UIItemType::SidebarNewTabButton,
                            (x, w),
                            row_y,
                        )?;
                        let (label_color, hint_color) = match self.config.sidebar_new_tab_style {
                            // The one filled button of the sidebar: it is
                            // what the bottom edge is for.
                            config::SidebarNewTabStyle::Filled => {
                                let base =
                                    self.user_chrome_color(|c| c.new_tab).unwrap_or(sb.ring.b);
                                let fill = if hovered {
                                    lerp_rgba(base, active_fg, 0.16)
                                } else {
                                    base
                                };
                                let label = self
                                    .user_chrome_color(|c| c.new_tab_text)
                                    .unwrap_or_else(|| contrast_label_color(fill, surface));
                                self.sidebar_rounded_fill(
                                    layers,
                                    1,
                                    euclid::rect(x, row_y + offset, w, row_height as f32),
                                    footer_radius.min(w * 0.5),
                                    fill,
                                )?;
                                (label, lerp_rgba(fill, label, 0.72))
                            }
                            // Drawn like the footer's other buttons.
                            config::SidebarNewTabStyle::Plain => {
                                let label = if hovered { active_fg } else { plain_fg };
                                (label, inactive_fg.mul_alpha(0.78))
                            }
                        };
                        // The bound shortcut at the right, when the label
                        // still fits at full length beside it.
                        let hint =
                            self.shortcut_text(&config::keyassignment::KeyAssignment::SpawnTab(
                                config::keyassignment::SpawnTabDomain::CurrentPaneDomain,
                            ));
                        let pad = FOOTER_SEGMENT_PAD * 1.5;
                        let room = (w - pad * 2.).max(0.);
                        let hint_w = hint
                            .as_deref()
                            .map_or(0., |hint| self.ui_text_width(UiFont::Regular, hint));
                        let full = NEW_TAB_LABELS[0];
                        let line_h = self.ui_line_height(UiFont::Medium);
                        let label_y = row_y + (row_height as f32 - line_h) * 0.5 + offset;
                        match hint.as_deref() {
                            Some(hint)
                                if self.ui_text_width(UiFont::Medium, full)
                                    + hint_w
                                    + 16. * dpi_scale
                                    <= room =>
                            {
                                self.paint_ui_text(
                                    layers,
                                    UiFont::Medium,
                                    full,
                                    x + pad,
                                    label_y,
                                    room - hint_w,
                                    label_color,
                                    Align::Left,
                                )?;
                                self.paint_ui_text(
                                    layers,
                                    UiFont::Regular,
                                    hint,
                                    x + pad + room - hint_w,
                                    row_y
                                        + (row_height as f32
                                            - self.ui_line_height(UiFont::Regular))
                                            * 0.5
                                        + offset,
                                    hint_w,
                                    hint_color,
                                    Align::Right,
                                )?;
                            }
                            _ => {
                                let room = (w - FOOTER_SEGMENT_PAD * 2.).max(0.);
                                let label = NEW_TAB_LABELS.iter().find(|label| {
                                    self.ui_text_width(UiFont::Medium, label) <= room
                                });
                                if let Some(label) = label {
                                    self.paint_ui_text(
                                        layers,
                                        UiFont::Medium,
                                        label,
                                        x,
                                        label_y,
                                        w,
                                        label_color,
                                        Align::Center,
                                    )?;
                                }
                            }
                        }
                    }
                    // SSH: left connects to the host the button names, right
                    // opens the host menu.
                    SidebarFooterItem::Ssh => {
                        let (bg, fg, offset, _) = paint_create_segment(
                            self,
                            layers,
                            UIItemType::SidebarSshLaunchButton,
                            (x, w),
                            row_y,
                        )?;
                        let cols =
                            chrome_text_cols((w - FOOTER_SEGMENT_PAD * 2.).max(0.), cell_width);
                        let ssh_default = self.ssh_default_host_label();
                        if let Some(label) = ssh_button_label(ssh_default.as_deref(), cols) {
                            let label_w = self.ui_text_width(
                                crate::termwindow::tgz_ui_text::UiFont::Regular,
                                &label,
                            );
                            render_text(
                                self,
                                layers,
                                &label,
                                &CellAttributes::default(),
                                x + ((w - label_w) * 0.5).max(0.),
                                row_y + text_inset_y + offset,
                                label_w + 0.5,
                                fg,
                                bg,
                            )?;
                        }
                    }
                    // The rest of the library and the user's own buttons:
                    // a glyph, a label when there is room, one action.
                    other => {
                        let custom = match other {
                            SidebarFooterItem::Custom(id) => Some((
                                self.config
                                    .sidebar_buttons
                                    .get(id)
                                    .and_then(|button| button.icon.clone())
                                    .filter(|icon| !icon.trim().is_empty()),
                                self.sidebar_custom_button_label(id),
                            )),
                            _ => None,
                        };
                        let look = tgz_footer::action_look(other);
                        let (glyph, labels): (Option<String>, Vec<&str>) = match (&custom, look) {
                            (Some((icon, label)), _) => (icon.clone(), vec![label.as_str()]),
                            (None, Some((glyph, labels))) => {
                                (Some(glyph.to_string()), labels.to_vec())
                            }
                            (None, None) => (None, Vec::new()),
                        };
                        let (bg, fg, offset, _) = paint_create_segment(
                            self,
                            layers,
                            UIItemType::SidebarFooterAction(other),
                            (x, w),
                            row_y,
                        )?;
                        let cell_w = cell_width as f32;
                        let glyph_cols = glyph
                            .as_deref()
                            .map_or(0, |glyph| unicode_column_width(glyph, None).max(1));
                        let glyph_w = glyph_cols as f32 * cell_w;
                        let inner = (w - FOOTER_SEGMENT_PAD * 2.).max(0.);
                        let label_room = if glyph.is_some() {
                            inner - glyph_w - ACTION_ICON_GAP
                        } else {
                            inner
                        };
                        let cols = chrome_text_cols(label_room.max(0.), cell_width);
                        // A button with no glyph still has to say something:
                        // as much of its label as there is room for.
                        let label: Option<String> = match fit_label(&labels, cols) {
                            Some(label) => Some(label.to_string()),
                            None if glyph.is_none() => labels.first().and_then(|label| {
                                let cut: String = label.chars().take(cols.max(1)).collect();
                                (!cut.is_empty()).then_some(cut)
                            }),
                            None => None,
                        };
                        let label_w = label.as_deref().map_or(0., |label| {
                            self.ui_text_width(
                                crate::termwindow::tgz_ui_text::UiFont::Regular,
                                label,
                            )
                        });
                        let group_w = glyph_w
                            + label_w
                            + if glyph.is_some() && label.is_some() {
                                ACTION_ICON_GAP
                            } else {
                                0.
                            };
                        let mut text_x = x + ((w - group_w) * 0.5).max(0.);
                        if let Some(glyph) = glyph.as_deref() {
                            render_text(
                                self,
                                layers,
                                glyph,
                                &CellAttributes::default(),
                                text_x,
                                row_y + text_inset_y + offset,
                                glyph_w + 0.5,
                                fg,
                                bg,
                            )?;
                            text_x += glyph_w + ACTION_ICON_GAP;
                        }
                        if let Some(label) = label.as_deref() {
                            render_text(
                                self,
                                layers,
                                label,
                                &CellAttributes::default(),
                                text_x,
                                row_y + text_inset_y + offset,
                                label_w + 0.5,
                                fg,
                                bg,
                            )?;
                        }
                    }
                }
            }
        }

        // Customizing: a bar above the footer says what to do and how to
        // stop, and the button being dragged is outlined.
        if self.sidebar_footer_edit {
            // A grip in each gap between two buttons: drag it to change how
            // the row is shared. Registered after the buttons so it wins the
            // few pixels it overlaps them by.
            let grip_w = (2. * dpi_scale).max(2.);
            let grip_reach = 4. * dpi_scale;
            for pair in painted_slots.windows(2) {
                let (slot, next) = (pair[0], pair[1]);
                if slot.row != next.row {
                    continue;
                }
                let edge = slot.x + slot.w;
                self.filled_rectangle(
                    layers,
                    2,
                    euclid::rect(
                        edge + (GAP - grip_w) * 0.5,
                        slot.y + slot.h * 0.25,
                        grip_w,
                        slot.h * 0.5,
                    ),
                    accent,
                )?;
                self.ui_items.push(UIItem {
                    x: (edge - grip_reach).max(0.) as usize,
                    y: slot.y as usize,
                    width: (GAP + grip_reach * 2.) as usize,
                    height: slot.h as usize,
                    item_type: UIItemType::SidebarFooterResize(slot.item),
                });
            }
            let bar_y = footer_top_y - footer_stride;
            let cell_w = cell_width as f32;
            let done_w = (4. * cell_w + FOOTER_SEGMENT_PAD * 2.).min(item_w);
            let reset_w = 5. * cell_w + FOOTER_SEGMENT_PAD * 2.;
            let add_w = (cell_w + FOOTER_SEGMENT_PAD * 2.).max(row_height as f32);
            let done_x = item_x + item_w - done_w;
            // `+` before Reset when the bar cannot hold both: adding a
            // button has no other way in, Reset is a convenience.
            let show_add = item_w >= done_w + GAP + add_w;
            let add_x = done_x - GAP - add_w;
            let show_reset = show_add && item_w >= done_w + GAP + add_w + GAP + reset_w;
            let reset_x = add_x - GAP - reset_w;
            let mut buttons = vec![(FooterEditAction::Done, "Done", done_x, done_w)];
            if show_add {
                buttons.push((FooterEditAction::Add, "+", add_x, add_w));
            }
            if show_reset {
                buttons.push((FooterEditAction::Reset, "Reset", reset_x, reset_w));
            }
            // Left on and forgotten, the mode would keep every button inert:
            // Done pulses once the user has been idle a while.
            let (nudge, wake) = footer_edit_nudge(
                self.sidebar_footer_edit_touched.elapsed(),
                self.sidebar_animation_gates().nudge,
            );
            match wake {
                NudgeWake::After(wait) => self.schedule_sidebar_frame(Instant::now() + wait),
                NudgeWake::NextFrame => self.schedule_sidebar_frame(next_agent_pulse_frame_due()),
                NudgeWake::Never => {}
            }
            for (action, label, x, w) in buttons {
                let (mut bg, mut fg, offset, hovered) = paint_create_segment(
                    self,
                    layers,
                    UIItemType::SidebarFooterEdit(action),
                    (x, w),
                    bar_y,
                )?;
                if action == FooterEditAction::Done && nudge > 0. && !hovered {
                    bg = lerp_rgba(bg, accent, 0.5 * nudge);
                    self.sidebar_bordered_fill(
                        layers,
                        1,
                        euclid::rect(x, bar_y + offset, w, row_height as f32),
                        footer_radius.min(w * 0.5),
                        (2. * dpi_scale).max(2.),
                        bg,
                        lerp_rgba(sb.row_border, accent, nudge),
                    )?;
                    fg = contrast_label_color(bg, fg);
                }
                let label_w =
                    self.ui_text_width(crate::termwindow::tgz_ui_text::UiFont::Regular, label);
                render_text(
                    self,
                    layers,
                    label,
                    &CellAttributes::default(),
                    x + ((w - label_w) * 0.5).max(0.),
                    bar_y + text_inset_y + offset,
                    label_w + 0.5,
                    fg,
                    bg,
                )?;
            }
            let hint_right = if show_reset {
                reset_x
            } else if show_add {
                add_x
            } else {
                done_x
            } - GAP;
            let hint_cols = chrome_text_cols((hint_right - item_x - PAD_X).max(0.), cell_width);
            if let Some(hint) = fit_label(&["Drag to arrange", "Drag", ""], hint_cols) {
                if !hint.is_empty() {
                    let hint_w =
                        self.ui_text_width(crate::termwindow::tgz_ui_text::UiFont::Regular, hint);
                    render_text(
                        self,
                        layers,
                        hint,
                        &CellAttributes::default(),
                        item_x + PAD_X,
                        bar_y + text_inset_y,
                        hint_w + 0.5,
                        accent,
                        surface,
                    )?;
                }
            }
            let dragged = self
                .dragging
                .as_ref()
                .and_then(|(item, _)| footer_item_for(&item.item_type));
            if let Some(slot) = painted_slots.iter().find(|slot| Some(slot.item) == dragged) {
                let stroke = (2. * dpi_scale).max(2.);
                for edge in [
                    euclid::rect(slot.x, slot.y, slot.w, stroke),
                    euclid::rect(slot.x, slot.y + slot.h - stroke, slot.w, stroke),
                    euclid::rect(slot.x, slot.y, stroke, slot.h),
                    euclid::rect(slot.x + slot.w - stroke, slot.y, stroke, slot.h),
                ] {
                    self.filled_rectangle(layers, 2, edge, accent)?;
                }
            }
        }
        self.sidebar_footer_slots = painted_slots;

        self.ui_items.push(UIItem {
            x: match self.config.sidebar_position {
                SidebarPosition::Left => left as usize + width.saturating_sub(RESIZE_GRIP_W),
                SidebarPosition::Right => left as usize,
            },
            y: top as usize,
            width: RESIZE_GRIP_W,
            height: height as usize,
            item_type: UIItemType::SidebarResize { start_width: width },
        });

        // Agent herd section: rendered between the tab list and bottom controls.
        if let Some(agent_metrics) = self.sidebar_agent_herd_metrics(top, height, row_height as f32)
        {
            let section_bottom = self.sidebar_bottom_controls_top(top, height, row_height as f32);
            self.set_ui_area(crate::termwindow::tgz_ui_text::UiArea::Agents);
            self.paint_agent_herd_section(
                layers,
                width as f32,
                left as f32,
                top as f32,
                section_bottom,
                agent_metrics,
            )?;
        }

        Ok(())
    }

    /// Populate `AgentHerdState` from the per-pane agent detection cache.
    /// Converts the older `AgentPaneState` detections into the new
    /// `HerdAgent` model so the agent section renders with live data.
    fn update_agent_herd_state(&mut self) {
        self.kick_agent_herd_scan();
        if self.config.agent_ui.section.show_tokens {
            crate::termwindow::tgz_usage_menu::keep_history_warm();
        }
        let mux = Mux::get();
        let Some(window) = mux.get_window(self.mux_window_id) else {
            return;
        };
        let mut panes: Vec<PaneAgentRow> = Vec::new();

        let tab_count = window.count_tabs();
        // Every tab's panes, in tab order: what the restore snapshot groups
        // agents by.
        let tab_panes: Vec<Vec<PaneId>> = window
            .iter_tabs()
            .map(|tab| {
                tab.iter_panes_ignoring_zoom()
                    .into_iter()
                    .map(|pos| pos.pane.pane_id())
                    .collect()
            })
            .collect();
        let window_panes: HashSet<PaneId> = tab_panes.iter().flatten().copied().collect();
        // The mux borrow has to go before `detect_agent_pane`, which reaches
        // back into the mux for each pane.
        drop(window);

        for tab_idx in 0..tab_count {
            for (pane, agent) in self.sidebar_agent_panes_for_tab_idx(tab_idx) {
                let pane_id = pane.pane_id();

                let vendor = match agent.kind {
                    AgentKind::Claude => AgentVendor::Claude,
                    AgentKind::Codex => AgentVendor::Codex,
                    AgentKind::Gemini => AgentVendor::Gemini,
                    AgentKind::OpenCode => AgentVendor::OpenCode,
                    AgentKind::Copilot => AgentVendor::Copilot,
                    AgentKind::Cursor => AgentVendor::Cursor,
                    AgentKind::Amp => AgentVendor::Amp,
                    AgentKind::Antigravity => AgentVendor::Antigravity,
                    AgentKind::Unknown(_) => {
                        AgentVendor::Custom(agent.adapter_id.clone().unwrap_or_default())
                    }
                };

                // The repo root, not the cwd's parent: `belongs_to_project`
                // compares roots exactly, so a parent directory made the pane row
                // fail project scoping whenever the pane sat at the repo root.
                let project_root = agent.cwd.as_deref().and_then(project_root_off_thread);
                // Binding compares this against a session file's own `cwd`. A
                // session written inside a WSL distro records a Linux path,
                // while the pane running `wsl.exe` reports a Windows or UNC one,
                // so on that pairing the two never matched and every WSL agent
                // rendered detached. `project_root` above deliberately keeps the
                // untranslated path -- it is stat'ed, not compared.
                let cwd = self.pane_cwd_for_session_match(&pane, agent.cwd);

                panes.push(PaneAgentRow {
                    pane_id,
                    provider: agent.adapter_id.clone().or_else(|| {
                        // Unknown panes remain eligible for a disk session's cwd
                        // binding. An empty custom id would reject that match.
                        (!matches!(&vendor, AgentVendor::Custom(id) if id.is_empty()))
                            .then(|| vendor.adapter_id().to_string())
                    }),
                    title: agent.model.as_deref().unwrap_or(vendor.label()).to_string(),
                    status: herd_status_from_agent(agent.status),
                    model: agent.model,
                    session_id: agent.session_id,
                    cwd,
                    project_root,
                    git_branch: None,
                    pids: foreground_process_pids(&pane),
                    input_tokens: agent.input_tokens,
                    output_tokens: agent.output_tokens,
                    context_percent: None,
                    cost: agent.cost,
                    activity: agent.activity,
                    can_attach: agent.actions.attach,
                    can_open_logs: agent.actions.open_logs,
                    program_reported: agent.program_reported,
                });
            }
        }

        // Sessions read off disk. Each one is bound to a pane by the join
        // below, so a session and the pane running it collapse into one row
        // instead of appearing twice.
        let sessions = self
            .agent_herd_session_cache
            .as_ref()
            .map(|(_, cached)| {
                herd_sessions_for_display(
                    cached,
                    &self.config.agent_ui.adapters,
                    self.config.agent_ui.section.show_non_interactive,
                )
            })
            .unwrap_or_default();

        // A session whose own environment names a pane of this window is in
        // that pane, whether or not screen detection has recognised it yet. A
        // WSL agent often is not recognised -- its foreground process is
        // `wslhost.exe`, and a fresh prompt has none of the text detection
        // looks for -- and with no row to bind to, the session rendered
        // detached and was never recorded for "Reopen last window".
        for session in &sessions {
            let Some(hint) = session.pane_hint else {
                continue;
            };
            if !window_panes.contains(&hint) || panes.iter().any(|row| row.pane_id == hint) {
                continue;
            }
            panes.push(PaneAgentRow {
                pane_id: hint,
                provider: Some(session.vendor.adapter_id().to_string()),
                title: session.vendor.label().to_string(),
                status: crate::agent_herd::HerdStatus::Unknown,
                model: None,
                session_id: None,
                cwd: None,
                project_root: None,
                git_branch: None,
                pids: HashSet::new(),
                input_tokens: None,
                output_tokens: None,
                context_percent: None,
                cost: None,
                activity: None,
                can_attach: false,
                can_open_logs: false,
                program_reported: false,
            });
        }

        let mut agents = crate::agent_herd::join_sessions_with_panes(sessions, panes);
        // Apply pending resume bindings. OpenCode panes report no cwd, so the
        // join above leaves resumed sessions detached; match each to the first
        // still-unclaimed pane whose provider matches and whose id is above the
        // floor captured when resume was clicked.
        self.apply_resume_binds(&mut agents);
        // Before project scoping: the snapshot is about this window, not about
        // whatever project the active pane happens to sit in.
        self.record_agent_window_sessions(&agents, &tab_panes);
        self.drive_auto_continue(&agents);

        // Also before project scoping: every tab row shows its agent's name
        // and context use, whichever project the Agents section is showing.
        {
            let mut info = self.herd_tab_info.borrow_mut();
            info.clear();
            // Sessions already tied to an agent: a pane with no session of
            // its own must not borrow one of their readings.
            let claimed: HashSet<String> = agents
                .iter()
                .filter_map(|agent| agent.session_id.clone())
                .collect();
            for agent in &agents {
                if let Some(pane_id) = agent.pane_id {
                    info.insert(
                        pane_id,
                        crate::termwindow::HerdTabInfo {
                            name: agent.name.clone(),
                            session_id: agent.session_id.clone(),
                            model: agent.model.clone(),
                            last_turn_at: agent.last_turn_at,
                            // Claude Code's own figure from its status
                            // line first: it is read within a moment of
                            // being written, and covers a session whose
                            // transcript is not saved. The transcript's
                            // figure arrives with the next herd scan.
                            context_percent: (agent.provider == "claude")
                                .then(|| {
                                    // A pane that was not tied to a session
                                    // reports no folder either: ask the pane
                                    // itself, in the form Claude Code
                                    // reports (a Linux path inside WSL).
                                    let cwd = agent.cwd.clone().or_else(|| {
                                        Mux::get()
                                            .get_pane(pane_id)
                                            .and_then(|pane| pane_native_cwd(&pane))
                                    });
                                    crate::agent_herd::quota::claude_context_percent(
                                        agent.session_id.as_deref(),
                                        cwd.as_deref(),
                                        &claimed,
                                    )
                                })
                                .flatten()
                                .or(agent.context_percent),
                            subagents: agent
                                .subagents
                                .iter()
                                .filter(|sub| {
                                    crate::agent_herd::subagent_is_working(sub, SystemTime::now())
                                })
                                .map(|sub| {
                                    if sub.description.trim().is_empty() {
                                        sub.agent_type.clone()
                                    } else {
                                        sub.description.clone()
                                    }
                                })
                                .collect(),
                        },
                    );
                }
            }
        }

        let view = self.agent_herd_state.borrow().view;
        let current_project = self.current_project_root();
        let mut agents = if view == crate::agent_herd::HerdView::AllGrouped {
            // All projects: skip per-project scoping so every agent shows.
            agents
        } else {
            scope_herd_agents_to_project(agents, current_project.as_deref())
        };

        // Attention episodes. Focusing an agent's pane acknowledges its current
        // episode and the acknowledgement sticks until the episode ends, so the
        // mark does not come back the moment focus moves elsewhere.
        let attention_now = SystemTime::now();
        let focused_active = self.focused_active_pane_id();
        {
            let mut state = self.agent_herd_state.borrow_mut();
            let mut live: std::collections::HashSet<crate::agent_herd::AgentKey> =
                std::collections::HashSet::new();
            for agent in &agents {
                if !agent.display_status(attention_now).is_attention() {
                    continue;
                }
                let key = agent.key();
                live.insert(key.clone());
                if agent.pane_id.is_some() && agent.pane_id == focused_active {
                    state.attention_acked.insert(key);
                }
            }
            // An episode that ended takes its acknowledgement with it.
            state.attention_acked.retain(|key| live.contains(key));
        }
        let attention_acked = self.agent_herd_state.borrow().attention_acked.clone();
        let attention_live = |agent: &crate::agent_herd::HerdAgent| {
            herd_attention_is_live(
                agent.display_status(attention_now).is_attention(),
                agent.pane_id,
                focused_active,
                attention_acked.contains(&agent.key()),
            )
        };

        // Surface attention-needing agents first so they are not buried.
        if self.config.agent_ui.section.sort_attention_first {
            agents.sort_by_key(|agent| (!attention_live(agent), agent.name.clone()));
        }

        // Scans only run from paint. While a background subagent is pending,
        // the only news is a notification landing in the parent transcript,
        // and nothing on screen changes until it does -- so keep frames (and
        // with them scans) coming at the refresh interval even when every
        // animation gate is off.
        let now = SystemTime::now();
        if agents.iter().any(|agent| {
            agent
                .subagents
                .iter()
                .any(|sub| sub.pending && crate::agent_herd::subagent_is_working(sub, now))
        }) {
            let refresh =
                Duration::from_millis(self.config.agent_ui.section.refresh_ms.clamp(100, 10000));
            self.schedule_sidebar_frame(Instant::now() + refresh);
        }

        let mut state = self.agent_herd_state.borrow_mut();
        state.agents = agents;
        // The list is rebuilt every refresh; keep a now-too-large scroll offset
        // from stranding the view past the end.
        if state.scroll_offset > state.agents.len() {
            state.scroll_offset = state.agents.len();
        }
    }

    /// Match still-detached resumed sessions to the panes they spawned.
    ///
    /// See `agent_resume_binds`. A bind is spent once it claims a pane; stale
    /// binds (older than their 30s expiry) are dropped so a long-dead resume
    /// click cannot later kidnap an unrelated pane.
    fn apply_resume_binds(&self, agents: &mut [crate::agent_herd::HerdAgent]) {
        let mut binds = self.agent_resume_binds.borrow_mut();
        binds.retain(|(_, _, _, expiry)| *expiry > Instant::now());
        if binds.is_empty() {
            return;
        }
        let mux = Mux::get();
        let claimed: Vec<PaneId> = agents.iter().filter_map(|agent| agent.pane_id).collect();
        for (session_id, provider, floor, _) in binds.iter() {
            // The resumed agent is detached and carries this session id.
            let Some(agent) = agents
                .iter_mut()
                .find(|a| a.session_id.as_deref() == Some(session_id) && a.pane_id.is_none())
            else {
                continue;
            };
            // First pane with a matching provider and an id above the floor
            // that is not already bound to some other agent.
            let target = mux.iter_panes().into_iter().find(|pane| {
                let id = pane.pane_id();
                if id <= *floor as usize {
                    return false;
                }
                if claimed.contains(&id) {
                    return false;
                }
                let pane_provider = pane
                    .copy_user_vars()
                    .get("agent.adapter")
                    .cloned()
                    .or_else(|| pane.get_foreground_process_name(CachePolicy::AllowStale));
                match pane_provider.as_deref() {
                    None => false,
                    Some(p) => p == provider,
                }
            });
            if let Some(pane) = target {
                agent.pane_id = Some(pane.pane_id());
                agent.status = crate::agent_herd::HerdStatus::Working;
            }
        }
    }

    /// Note which agent sessions this window is running, and how they sit in
    /// its tabs, and persist that when it changes.
    ///
    /// Runs on the paint path, so the per-frame cost is a filter plus one
    /// comparison against the last thing written; identity excludes status, so a
    /// working->idle flip writes nothing. The pane-tree walk that recovers a
    /// tab's splits only runs for tabs with two or more agents, and only when
    /// the session set changed or [`SNAPSHOT_WRITE_INTERVAL`] has passed since
    /// the last walk -- so a resize is picked up within seconds, not per frame.
    /// The write itself is a worker-thread job.
    fn record_agent_window_sessions(&mut self, agents: &[HerdAgent], tab_panes: &[Vec<PaneId>]) {
        if self.config.agent_ui.launcher.restore_last_window_sessions == 0 {
            return;
        }
        // Before the first disk scan lands the live set is trivially empty, and
        // recording that would look like "this window had no agents".
        if self.agent_herd_session_cache.is_none() {
            return;
        }

        self.log_unrecorded_agent_panes(agents);

        let recorded = window_agent_sessions(agents, |pane_id| self.pane_wsl_distro(pane_id));

        // An empty set is never persisted, whether or not this window has written
        // before. The snapshot is a restore point, not a live mirror: a window
        // whose agents have exited -- which is what every shutdown looks like on
        // the last frame -- must leave its own restore point alone. Overwriting
        // it with `[]` used to destroy it silently, and `pick_last_window` then
        // skipped the entry for being empty, so the "Reopen last window" row
        // never appeared again.
        //
        // The same holds for the list the close handler persists: it keeps the
        // last non-empty set. Clearing it here meant the close-time write --
        // the one that marks the entry `closed_cleanly` and catches changes the
        // write throttle deferred -- found nothing to write.
        if recorded.is_empty() {
            return;
        }
        // Shells ride along with the agents, never on their own: a window
        // whose agents all exited -- every shutdown -- must keep its agents.
        let mut recorded = recorded;
        if self.config.agent_ui.launcher.restore_shells {
            let shells = self.window_shell_entries(tab_panes, &recorded);
            recorded.extend(shells);
        }

        let same_sessions = {
            let mut now: Vec<&SnapshotSession> = recorded.iter().map(|(_, s)| s).collect();
            let mut before: Vec<&SnapshotSession> =
                self.agent_window_sessions.sessions.iter().collect();
            now.sort_by(|a, b| (&a.adapter_id, &a.session_id).cmp(&(&b.adapter_id, &b.session_id)));
            before.sort_by(|a, b| {
                (&a.adapter_id, &a.session_id).cmp(&(&b.adapter_id, &b.session_id))
            });
            now == before
        };
        let layout_is_fresh = self
            .agent_layout_checked_at
            .is_some_and(|at| at.elapsed() < SNAPSHOT_WRITE_INTERVAL);
        if !(same_sessions && layout_is_fresh) {
            let window_id = self.mux_window_id;
            let snapshot = window_agent_layout(recorded, tab_panes, |tab_idx| {
                // Clone the tab out so the window guard is gone before
                // `codec_pane_tree`, which looks the window up itself.
                let tab = Mux::get()
                    .get_window(window_id)?
                    .get_tab_at_idx(tab_idx)
                    .cloned()?;
                pane_layout_tree(&tab.codec_pane_tree())
            });
            self.agent_layout_checked_at = Some(Instant::now());
            self.agent_window_sessions = snapshot;
        }
        let snapshot = self.agent_window_sessions.clone();

        if let Some((_, previous)) = &self.agent_snapshot_written {
            if *previous == snapshot {
                return;
            }
        }

        if let Some((written_at, _)) = &self.agent_snapshot_written {
            if written_at.elapsed() < SNAPSHOT_WRITE_INTERVAL {
                // Schedule a frame so a deferred write is not lost when the
                // window goes quiet immediately after the change.
                self.update_next_frame_time(Some(Instant::now() + SNAPSHOT_WRITE_INTERVAL));
                return;
            }
        }

        self.agent_snapshot_written = Some((Instant::now(), snapshot.clone()));

        let key = tgz_last_session::window_key(self.mux_window_id as usize);
        promise::spawn::spawn_into_new_thread(move || {
            tgz_last_session::record_window_sessions(key, snapshot, false);
            Ok::<(), anyhow::Error>(())
        })
        .detach();
    }

    /// Every live pane of this window that is not a recorded agent, as a shell
    /// to reopen in its domain and folder. The worktree picker is left out: it
    /// is a tool, not a place.
    fn window_shell_entries(
        &self,
        tab_panes: &[Vec<PaneId>],
        recorded: &[(PaneId, SnapshotSession)],
    ) -> Vec<(PaneId, SnapshotSession)> {
        let agent_panes: HashSet<PaneId> = recorded.iter().map(|(pane, _)| *pane).collect();
        let mux = Mux::get();
        tab_panes
            .iter()
            .flatten()
            .copied()
            .filter(|pane_id| !agent_panes.contains(pane_id))
            .filter_map(|pane_id| {
                let pane = mux.get_pane(pane_id)?;
                if pane.is_dead() || is_worktree_pane(&pane) {
                    return None;
                }
                let domain = mux.get_domain(pane.domain_id())?.domain_name().to_string();
                let cwd = pane_working_dir(&pane)?;
                let distro = wsl_paths::distro_for_domain(&domain, &self.config);
                Some((
                    pane_id,
                    SnapshotSession::shell(pane_id, domain, cwd, distro),
                ))
            })
            .collect()
    }

    /// The WSL distro `pane_id` runs in, or `None` for any other pane. Always
    /// `None` off Windows.
    fn pane_wsl_distro(&self, pane_id: PaneId) -> Option<String> {
        if !cfg!(windows) {
            return None;
        }
        let mux = Mux::get();
        let pane = mux.get_pane(pane_id)?;
        let domain = mux.get_domain(pane.domain_id())?;
        wsl_paths::distro_for_domain(domain.domain_name(), &self.config)
    }

    /// `agent_ui.auto_continue`: type `continue` into an agent whose turn
    /// ended on a temporary API error, after a back-off and a few times at
    /// most (see `tgz_auto_continue`).
    ///
    /// Gated like Stop and Resume: the switch, `enable_control_actions` (or
    /// the pane's own opt-in var) and trusted evidence for the pane. Visible
    /// text alone never types into a pane.
    fn drive_auto_continue(&mut self, agents: &[HerdAgent]) {
        use crate::termwindow::tgz_auto_continue::{Step, Tracker, MAX_ATTEMPTS};
        static TRACKER: LazyLock<Mutex<Tracker>> = LazyLock::new(Default::default);
        if !self.config.agent_ui.auto_continue {
            return;
        }
        let mux = Mux::get();
        let now = Instant::now();
        let mut tracker = TRACKER.lock().unwrap();
        tracker.retain(|pane_id| mux.get_pane(pane_id).is_some_and(|pane| !pane.is_dead()));
        for agent in agents {
            let Some(pane_id) = agent.pane_id else {
                continue;
            };
            let Some(pane) = mux.get_pane(pane_id) else {
                continue;
            };
            let allowed = self.detect_agent_pane(&pane).is_some_and(|state| {
                agent_control_actions_allowed(
                    self.config.agent_ui.enable_control_actions,
                    state.trusted_controls,
                    &pane.copy_user_vars(),
                )
            });
            let error_id = agent.retry_error.as_deref().filter(|_| allowed);
            match tracker.observe(pane_id, error_id, now) {
                Step::Nothing => {}
                Step::Wait(due) => self.update_next_frame_time(Some(due)),
                Step::Send(attempt) => {
                    log::info!(
                        "auto-continue: pane {pane_id} ({}), attempt {attempt}",
                        agent.provider
                    );
                    pane.send_paste("continue").ok();
                    pane.writer().write_all(b"\r").ok();
                    crate::termwindow::tgz_notify::status(
                        wezterm_toast_notification::ToastNotification {
                            title: "Auto-continue".to_string(),
                            message: format!(
                                "{}: API error, sent \u{201c}continue\u{201d} ({attempt} of {MAX_ATTEMPTS})",
                                agent.name
                            ),
                            url: None,
                            timeout: Some(Duration::from_secs(5)),
                        },
                    );
                }
                Step::GiveUp => {
                    crate::termwindow::tgz_notify::status(
                        wezterm_toast_notification::ToastNotification {
                            title: "Auto-continue".to_string(),
                            message: format!(
                                "{}: still failing after {MAX_ATTEMPTS} tries; leaving it to you",
                                agent.name
                            ),
                            url: None,
                            timeout: Some(Duration::from_secs(8)),
                        },
                    );
                }
            }
        }
    }

    /// Say, once per change, which agent panes the snapshot cannot record.
    ///
    /// A pane the herd recognises as an agent but that carries no session id
    /// (or no cwd) is silently missing from "Reopen last window". Logged when
    /// that set changes, never per frame, so the next "it only restored one of
    /// them" explains itself.
    fn log_unrecorded_agent_panes(&mut self, agents: &[HerdAgent]) {
        let unrecorded: Vec<&HerdAgent> = agents
            .iter()
            .filter(|agent| {
                agent.pane_id.is_some() && (agent.session_id.is_none() || agent.cwd.is_none())
            })
            .collect();
        let mut ids: Vec<PaneId> = unrecorded.iter().filter_map(|a| a.pane_id).collect();
        ids.sort_unstable();
        if ids == self.agent_unrecorded_panes {
            return;
        }
        self.agent_unrecorded_panes = ids;

        let (cache_age, cached) = match &self.agent_herd_session_cache {
            Some((at, sessions)) => (Some(at.elapsed()), Some(sessions.clone())),
            None => (None, None),
        };
        for agent in unrecorded {
            let reason = if agent.session_id.is_some() {
                "no cwd".to_string()
            } else {
                let same_cwd = cached
                    .as_ref()
                    .map(|sessions| {
                        sessions
                            .iter()
                            .filter(|s| {
                                s.vendor.adapter_id() == agent.provider
                                    && agent.cwd.as_deref() == Some(s.cwd.as_path())
                            })
                            .count()
                    })
                    .unwrap_or(0);
                if same_cwd > 1 {
                    format!("{same_cwd} sessions share its cwd and none matched its pid")
                } else {
                    "no session in the herd cache".to_string()
                }
            };
            log::info!(
                "restore snapshot: pane {} ({}, cwd {:?}) not recordable: {} (herd cache age {:?})",
                agent.pane_id.unwrap_or_default(),
                agent.provider,
                agent.cwd,
                reason,
                cache_age
            );
        }
    }

    /// Persist this window's agent sessions as it closes.
    ///
    /// Synchronous on purpose: the process may exit moments from now and a worker
    /// thread would be killed with it. Reuses what the paint path already
    /// computed, so there is no mux walk here either.
    pub(crate) fn persist_agent_window_sessions_on_close(&self) {
        if self.config.agent_ui.launcher.restore_last_window_sessions == 0 {
            return;
        }
        if self.agent_window_sessions.is_empty() {
            return;
        }
        tgz_last_session::record_window_sessions(
            tgz_last_session::window_key(self.mux_window_id as usize),
            self.agent_window_sessions.clone(),
            true,
        );
    }

    /// Repo root of the active pane, used to scope the herd to this project.
    fn current_project_root(&self) -> Option<PathBuf> {
        let pane = self.get_active_pane_or_overlay()?;
        let cwd = pane_working_dir(&pane)?;
        project_root_off_thread(&cwd)
    }

    /// A pane's cwd in the form a vendor session file would record it.
    ///
    /// Identity for an ordinary pane. For a pane inside a WSL domain the cwd
    /// arrives as a Windows or UNC path -- `wsl.exe`'s own directory, or an
    /// OSC 7 URL resolved against the host -- while the agent running in the
    /// distro writes a Linux path. Translating back to the distro's view is what
    /// lets `bind_by_cwd` compare the two.
    fn pane_cwd_for_session_match(
        &self,
        pane: &Arc<dyn Pane>,
        cwd: Option<PathBuf>,
    ) -> Option<PathBuf> {
        let cwd = cwd?;
        let domain = Mux::get()
            .get_domain(pane.domain_id())
            .map(|domain| domain.domain_name().to_string())?;
        let distro = wsl_paths::distro_for_domain(&domain, &self.config)?;
        let raw = cwd.to_string_lossy().to_string();
        if let Some(linux) = wsl_paths::windows_to_wsl(&raw, &distro) {
            return Some(PathBuf::from(linux));
        }
        // OSC 7 emitted inside the distro resolves to a UNC naming this machine
        // rather than the `wsl.localhost` share, which `windows_to_wsl` refuses.
        // That is the common case for a shell that reports its directory at all.
        if let Some(linux) = wsl_paths::unc_host_path_to_linux(&raw) {
            return Some(PathBuf::from(linux));
        }
        // Already a Linux path, or a UNC naming another distro. Either way the
        // untranslated value is the best answer available.
        Some(cwd)
    }

    /// `(distribution, username)` for each configured WSL domain.
    ///
    /// `distro_for_domain` already prefers a domain's configured distribution
    /// and falls back to stripping the `WSL:` prefix, so a hand-written domain
    /// name still resolves.
    ///
    /// Only distros a live pane of this process is running in. Reading a
    /// distro's `\\wsl.localhost\` share boots it, and the herd scan reads
    /// every 500ms: scanning every registered distro kept all of them --
    /// Docker Desktop's included -- running for as long as the terminal was
    /// open, and re-booted any that stopped. A distro with a pane open is
    /// running anyway, so reading it costs nothing extra.
    fn wsl_distro_specs(&self) -> Vec<(String, Option<String>)> {
        if !cfg!(windows) {
            return vec![];
        }
        let live = self.live_wsl_distros();
        // Memory only; this runs on the herd's cadence.
        wsl_paths::remember_session_distros(live.iter().cloned());
        self.wsl_specs_for(&live)
    }

    /// Distros a live pane of this process is running in.
    fn live_wsl_distros(&self) -> HashSet<String> {
        let mux = Mux::get();
        mux.iter_panes()
            .iter()
            .filter(|pane| !pane.is_dead())
            .filter_map(|pane| mux.get_domain(pane.domain_id()))
            .filter_map(|domain| wsl_paths::distro_for_domain(domain.domain_name(), &self.config))
            .collect()
    }

    /// [`Self::wsl_distro_specs`] plus every distro agents live in: those the
    /// agent probe found a CLI in, `agent_ui.launcher.wsl_distro`, and every
    /// distro remembered from earlier (this process or a previous one).
    ///
    /// For the session menus only. The live-pane rule above exists because the
    /// herd scans every 500ms; this scan runs when the user opens a menu, and
    /// resuming would boot the distro anyway. Without it, a window holding only
    /// cmd or PowerShell tabs listed none of the sessions its agents -- all
    /// inside WSL -- had written, and `exit` in the last agent pane of a distro
    /// took that distro's sessions out of the menu with it.
    fn wsl_session_distro_specs(&self) -> Vec<(String, Option<String>)> {
        if !cfg!(windows) {
            return vec![];
        }
        let live = self.live_wsl_distros();
        let probe_found: Vec<String> = self
            .wsl_agent_hits()
            .values()
            .map(|hit| hit.distro.clone())
            .chain(wsl_paths::distros_with_agents())
            .collect();
        let configured = self.config.agent_ui.launcher.wsl_distro.clone();
        wsl_paths::remember_session_distros(
            live.iter()
                .cloned()
                .chain(probe_found.iter().cloned())
                .chain(configured.clone()),
        );
        let wanted = session_scan_distros(
            live,
            probe_found,
            configured,
            wsl_paths::remembered_session_distros(),
        );
        self.wsl_specs_for(&wanted)
    }

    /// `(distribution, username)` for each configured WSL domain whose distro
    /// is in `distros`.
    fn wsl_specs_for(&self, live: &HashSet<String>) -> Vec<(String, Option<String>)> {
        if live.is_empty() {
            return vec![];
        }
        // The cached accessor, not the raw `Option` field: it supplies the
        // built-in domains for distros the user never named in config, and
        // unlike `Config::wsl_domains()` it does not spawn `wsl.exe` per call.
        let mut specs: Vec<(String, Option<String>)> = wsl_paths::wsl_domains(&self.config)
            .iter()
            .filter_map(|domain| {
                let distro = wsl_paths::distro_for_domain(&domain.name, &self.config)?;
                live.contains(&distro)
                    .then(|| (distro, domain.username.clone()))
            })
            .collect();
        specs.sort();
        specs.dedup();
        specs
    }

    /// Refresh vendor session files without blocking paint on filesystem I/O.
    fn kick_agent_herd_scan(&mut self) {
        let ttl = Duration::from_millis(self.config.agent_ui.section.refresh_ms.clamp(100, 10000));
        if !herd_scan_is_due(
            self.agent_herd_scan_started_at,
            self.agent_herd_session_cache
                .as_ref()
                .map(|(scanned_at, _)| *scanned_at),
            ttl,
            HERD_SCAN_WATCHDOG,
            Instant::now(),
        ) {
            return;
        }
        let Some(home) = dirs_next::home_dir() else {
            return;
        };
        let Some(window) = self.window.clone() else {
            return;
        };
        // Read config here; the worker has no handle on it.
        let distros = self.wsl_distro_specs();
        let poll_quota = self.config.agent_ui.section.show_quota;
        let want_relay = self.config.agent_ui.section.claude_usage_relay;
        let keep_finished = match self.config.agent_ui.section.finished_subagents_keep_ms {
            0 => None,
            ms => Some(Duration::from_millis(ms)),
        };

        self.agent_herd_scan_started_at = Some(Instant::now());
        let future = promise::spawn::spawn_into_new_thread(move || {
            let started = Instant::now();
            let roots = agent_session_roots(home, &distros);
            // Claude's rate limits: the relay is put in place (or taken out)
            // when due, then a few stats per home and a read only after a
            // Claude reply rewrote its sample. See `tgz_usage_relay`. The homes
            // the herd reads, plus any other running distro's usage found.
            {
                let mut relay_roots = roots.clone();
                for root in crate::termwindow::tgz_usage_menu::usage_roots() {
                    if !relay_roots.iter().any(|seen| seen.home == root.home) {
                        relay_roots.push(root);
                    }
                }
                crate::termwindow::tgz_usage_relay::tick(&relay_roots, want_relay, poll_quota);
            }
            let mut sessions = crate::agent_herd::default_registry().collect_all_from(&roots);
            if let Some(keep) = keep_finished {
                let now = SystemTime::now();
                for activity in sessions.iter_mut().filter_map(|s| s.activity.as_mut()) {
                    crate::agent_herd::prune_finished_subagents(
                        &mut activity.subagent_tree,
                        keep,
                        now,
                    );
                }
            }
            // A scan reads every vendor's store, WSL ones through the 9p share;
            // on a slow machine that is where the herd's latency goes.
            if started.elapsed() > Duration::from_secs(2) {
                log::info!(
                    "agent herd scan took {:?} for {} roots",
                    started.elapsed(),
                    roots.len()
                );
            }
            window.notify(TermWindowNotif::Apply(Box::new(move |term_window| {
                term_window.agent_herd_scan_started_at = None;
                term_window.agent_herd_session_cache = Some((Instant::now(), Arc::new(sessions)));
                // The herd, and the "Reopen last window" snapshot, are only
                // rebuilt on paint. Without asking for one, a quiet window sat
                // on the new sessions -- and did not start the next scan --
                // until something else redrew it, which is how an agent started
                // half a minute before the window closed never got recorded.
                if let Some(window) = term_window.window.as_ref() {
                    window.invalidate();
                }
            })));
            Ok::<(), anyhow::Error>(())
        });
        promise::spawn::spawn(async move {
            if let Err(err) = future.await {
                log::error!("agent herd session scan failed: {err:#}");
            }
        })
        .detach();
    }

    /// Render a single line of text as GPU quads.
    /// Draws a label that used to be a row of terminal cells in the chrome
    /// font instead. `y` is still the top of a cell-high line box, so callers
    /// that centre a cell keep working; a single glyph (an icon, a chevron)
    /// is centred in the width it was given, as it was in its cell.
    pub(crate) fn paint_chrome_text(
        &self,
        layers: &mut TripleLayerQuadAllocator,
        text: &str,
        x: f32,
        y: f32,
        pixel_width: f32,
        fg: LinearRgba,
        bold: bool,
    ) -> anyhow::Result<()> {
        use crate::termwindow::tgz_ui_text::{Align, UiFont};
        let font = if bold {
            UiFont::Medium
        } else {
            UiFont::Regular
        };
        let cell_height = self.render_metrics.cell_size.height as f32;
        let line_height = self.ui_line_height(font);
        let mut chars = text.chars();
        let single = chars.next().is_some() && chars.next().is_none();
        let top = y + (cell_height - line_height) * 0.5;
        if single {
            // An icon is drawn whole or not at all: it was given one cell,
            // and in this font it may be a little wider than that.
            let width = self.ui_text_width(font, text);
            self.paint_ui_text(
                layers,
                font,
                text,
                x + (pixel_width - width) * 0.5,
                top,
                width + 1.,
                fg,
                Align::Left,
            )?;
            return Ok(());
        }
        self.paint_ui_text(layers, font, text, x, top, pixel_width, fg, Align::Left)?;
        Ok(())
    }

    /// Width of `text` as [`Self::paint_chrome_text`] draws it, in pixels.
    pub(crate) fn chrome_text_width(&self, text: &str, bold: bool) -> f32 {
        use crate::termwindow::tgz_ui_text::UiFont;
        self.ui_text_width(
            if bold {
                UiFont::Medium
            } else {
                UiFont::Regular
            },
            text,
        )
    }

    /// `text` cut at its start so that it fits `max_px` in the chrome font:
    /// a path keeps its file name. See `tgz_ui_text::elide_start_px`.
    pub(crate) fn chrome_elide_start(&self, text: &str, max_px: f32, bold: bool) -> String {
        crate::termwindow::tgz_ui_text::elide_start_px(text, max_px, |piece| {
            self.chrome_text_width(piece, bold)
        })
    }

    fn paint_text(
        &mut self,
        layers: &mut TripleLayerQuadAllocator,
        text: &str,
        x: f32,
        y: f32,
        pixel_width: f32,
        fg: LinearRgba,
        bg: LinearRgba,
        bold: bool,
    ) -> anyhow::Result<()> {
        let _ = bg;
        self.paint_chrome_text(layers, text, x, y, pixel_width, fg, bold)
    }

    /// Paint the agent herd section above the sidebar's bottom controls.
    /// Renders a collapsible header with agent count, then each agent
    /// as a row with a status dot, vendor glyph, name, project, and
    /// status hint. Clicking a row expands inline detail.
    fn paint_agent_herd_section(
        &mut self,
        layers: &mut TripleLayerQuadAllocator,
        sidebar_w: f32,
        sidebar_left: f32,
        sidebar_top: f32,
        section_bottom: f32,
        metrics: SidebarAgentHerdMetrics,
    ) -> anyhow::Result<()> {
        let state = self.agent_herd_state.borrow();
        let collapsed = state.collapsed;
        let state_scroll_offset = state.scroll_offset;
        let agents = state.agents.clone();
        let expanded = state.expanded.clone();
        let selection = state.selection.clone();
        let nav_active = state.nav_active;
        let view_all = state.view == crate::agent_herd::HerdView::AllGrouped;
        let feedback = state
            .feedback
            .as_ref()
            .filter(|(_, at)| at.elapsed() < Duration::from_secs(5))
            .map(|(message, _)| message.clone());
        let attention_acked = state.attention_acked.clone();
        drop(state);
        // Which agent, if any, the user is looking at right now. `None` while
        // this window is unfocused, so an unfocused window never hides its own
        // attention marks.
        let focused_active = self.focused_active_pane_id();

        let dpi = (self.dimensions.dpi as f32 / 96.0).clamp(1.0, 2.5);
        // The same line height `sidebar_agent_herd_metrics` laid the rows out
        // with: a cell, or the Agents text when `sidebar_agents_font_size`
        // makes it taller (the caller set the Agents area).
        let cell_h = (self.render_metrics.cell_size.height as f32)
            .max(self.ui_line_height(crate::termwindow::tgz_ui_text::UiFont::Regular));
        // Text advance comes from the cell's own width; deriving it from
        // `cell_h` (as this section used to) over-estimates it by ~30%.
        let cell_w = self.render_metrics.cell_size.width as f32;
        let cell_w_cols = self.render_metrics.cell_size.width.max(0) as usize;
        let base_row_h = metrics.base_row_h;
        let header_h = metrics.header_h;
        let pad = metrics.pad;

        let sb = self.sidebar_palette();
        let bg = sb.surface;
        let fg = sb.text_active;
        let dim = sb.text_meta;

        let section_x = sidebar_left;
        let section_w = sidebar_w;
        let hit_x = match self.config.sidebar_position {
            SidebarPosition::Left => section_x,
            SidebarPosition::Right => section_x + RESIZE_GRIP_W as f32,
        };
        let hit_w = (section_w - RESIZE_GRIP_W as f32).max(0.);

        // Count agents.
        let agent_count = agents.len();
        let now = SystemTime::now();
        let attention_count = agents
            .iter()
            .filter(|agent| {
                herd_attention_is_live(
                    agent.display_status(now).is_attention(),
                    agent.pane_id,
                    focused_active,
                    attention_acked.contains(&agent.key()),
                )
            })
            .count();

        let content_h = metrics.content_h;
        let header_y = (section_bottom - header_h - content_h).max(sidebar_top);
        let header_rect = euclid::rect(section_x, header_y, section_w, header_h);
        self.filled_rectangle(layers, 0, header_rect, bg)?;

        // Chevron toggle.
        let chevron = if collapsed { "▸" } else { "▾" };
        self.paint_text(
            layers,
            chevron,
            section_x + pad,
            header_y + (header_h - cell_h) * 0.5,
            cell_h,
            fg,
            bg,
            false,
        )?;

        // "Agents", its count in a badge, then a note: feedback while it is
        // fresh, else how many need you and whether all projects are shown.
        // Nothing is joined with a middle dot.
        let note = agent_section_note(feedback.as_deref(), attention_count, view_all);
        // Sessions button, right-aligned in the header. Reserved before the
        // label is measured so a long "Agents - N - all" cannot run under it.
        let sessions_type = UIItemType::SidebarSessionsButton;
        let sessions = sessions_button_layout(section_x, section_w, pad, cell_w, dpi);
        let sessions_w = sessions.w;
        let sessions_x = sessions.x;
        let sessions_fits = sessions_x > section_x + pad + cell_h;
        let label_x = section_x + pad + cell_h + 4.0 * dpi;
        // Usage button, left of the sessions button and the same size. It is
        // the first to go when the header is narrow: the label needs room.
        let usage_type = UIItemType::SidebarUsageButton;
        // The window closest to its limit (see
        // `QuotaSnapshot::priority_band`): the button reads `Σ 28%` and fills
        // from the left as far. Used share, and whether it is critical.
        let usage_band = if self.config.agent_ui.section.show_quota {
            let now = std::time::SystemTime::now();
            crate::agent_herd::quota::snapshot()
                .priority_band(now)
                .map(|(_, band)| {
                    (
                        band.fraction(now),
                        band.used_percent,
                        crate::agent_herd::quota::gauge_level(band.used_percent),
                    )
                })
        } else {
            None
        };
        // The percentage while the header label keeps its room, else the
        // bare glyph at the sessions button's size.
        let usage_min_x = label_x + 10.0 * cell_w;
        let (usage_label, usage_w) = usage_band
            .map(|(_, used, _)| {
                let label = format!("Σ {:.0}%", used.round().max(0.));
                let w = label.chars().count() as f32 * cell_w + SESSIONS_BUTTON_PAD_X * dpi * 2.;
                (label, w)
            })
            .filter(|(_, w)| sessions_x - 4.0 * dpi - w > usage_min_x)
            .unwrap_or_else(|| ("Σ".to_string(), sessions_w));
        let usage_x = sessions_x - 4.0 * dpi - usage_w;
        let usage_fits = sessions_fits && usage_x > usage_min_x;
        let label_right = if usage_fits {
            usage_x - 4.0 * dpi
        } else if sessions_fits {
            sessions_x - 4.0 * dpi
        } else {
            section_x + section_w - pad
        };
        {
            use crate::termwindow::tgz_ui_text::{Align, UiFont};
            let text_y = header_y + (header_h - cell_h) * 0.5;
            let room = (label_right - label_x).max(0.);
            let name = "Agents";
            let name_w = self.ui_text_width(UiFont::Medium, name).min(room);
            self.paint_text(layers, name, label_x, text_y, name_w + 1., fg, bg, true)?;
            let mut x = label_x + name_w + 6.0 * dpi;
            let count = agent_count.to_string();
            let badge_pad = 5.0 * dpi;
            let badge_w = self.ui_text_width(UiFont::Small, &count) + badge_pad * 2.;
            let badge_h = (self.ui_line_height(UiFont::Small) + 2.0 * dpi).min(header_h);
            if x + badge_w <= label_right {
                let badge_y = header_y + (header_h - badge_h) * 0.5;
                self.sidebar_pill_fill(
                    layers,
                    1,
                    euclid::rect(x, badge_y, badge_w, badge_h),
                    badge_h * 0.5,
                    lerp_rgba(bg, fg, 0.12),
                )?;
                self.paint_ui_text(
                    layers,
                    UiFont::Small,
                    &count,
                    x,
                    badge_y + (badge_h - self.ui_line_height(UiFont::Small)) * 0.5,
                    badge_w,
                    fg,
                    Align::Center,
                )?;
                x += badge_w + 6.0 * dpi;
            }
            if let Some((note, urgent)) = note {
                if x < label_right {
                    self.paint_ui_text(
                        layers,
                        UiFont::Small,
                        &note,
                        x,
                        header_y + (header_h - self.ui_line_height(UiFont::Small)) * 0.5,
                        label_right - x,
                        if urgent { sb.attention } else { sb.text_idle },
                        Align::Left,
                    )?;
                }
            }
        }

        // Push UIItem for the header click.
        self.ui_items.push(UIItem {
            x: hit_x as usize,
            y: header_y as usize,
            width: hit_w as usize,
            height: header_h as usize,
            item_type: UIItemType::SidebarAgentSectionHeader,
        });

        if sessions_fits {
            // No startup prompt. A dropdown that opens itself over the terminal
            // on the first painted frame is a modal interruption for a feature
            // nobody asked for yet; the offer is reachable from this button,
            // from the launcher dropdown's restore row, from the
            // `RestoreLastWindowAgents` key assignment and from its command
            // palette entry, which is where a once-a-run action belongs.
            let sessions_hovered = self
                .last_ui_item
                .as_ref()
                .map(|item| item.item_type == sessions_type)
                .unwrap_or(false);
            let open = self.sessions_menu.is_some();
            let sessions_pressed = sessions_hovered
                && self.current_mouse_buttons.contains(&MousePress::Left)
                && self.pressed_ui_item.as_ref() == Some(&sessions_type);
            let sessions_fg = if sessions_hovered || open {
                fg
            } else {
                lerp_rgba(bg, fg, 0.62)
            };
            // Same construction as the Worktree / SSH / New Tab pills -- filled,
            // bordered, and offset a pixel while held -- just sized to a single
            // glyph. It is painted unconditionally rather than on hover so it
            // reads as a button at rest instead of appearing under the cursor.
            let sessions_fill = if sessions_pressed {
                sb.pressed_fill
            } else if sessions_hovered || open {
                sb.hover_fill
            } else {
                sb.search_fill
            };
            let sessions_offset = if sessions_pressed { 1. } else { 0. };
            let sessions_h = header_h - 4.0 * dpi;
            self.sidebar_bordered_fill(
                layers,
                1,
                euclid::rect(
                    sessions_x,
                    header_y + 2.0 * dpi + sessions_offset,
                    sessions_w,
                    sessions_h,
                ),
                (RADIUS * dpi).min(sessions_h * 0.5),
                dpi.max(1.),
                sessions_fill,
                sb.row_border,
            )?;
            self.paint_text(
                layers,
                "\u{21ba}",
                sessions.glyph_x,
                header_y + (header_h - cell_h) * 0.5 + sessions_offset,
                cell_w,
                sessions_fg,
                bg,
                false,
            )?;
            // After the header item: hit testing walks `ui_items` in reverse, so
            // the later push wins the overlap and the button is clickable even
            // though the header's own rect covers it.
            self.ui_items.push(UIItem {
                x: sessions_x as usize,
                y: header_y as usize,
                width: sessions_w as usize,
                height: header_h as usize,
                item_type: sessions_type,
            });
        }

        if usage_fits {
            // The same pill as the sessions button beside it.
            let usage_hovered = self
                .last_ui_item
                .as_ref()
                .map(|item| item.item_type == usage_type)
                .unwrap_or(false);
            let open = self.usage_menu.is_some();
            let usage_pressed = usage_hovered
                && self.current_mouse_buttons.contains(&MousePress::Left)
                && self.pressed_ui_item.as_ref() == Some(&usage_type);
            let usage_fg = if usage_hovered || open {
                fg
            } else {
                lerp_rgba(bg, fg, 0.62)
            };
            let usage_fill = if usage_pressed {
                sb.pressed_fill
            } else if usage_hovered || open {
                sb.hover_fill
            } else {
                sb.search_fill
            };
            let usage_offset = if usage_pressed { 1. } else { 0. };
            let usage_h = header_h - 4.0 * dpi;
            self.sidebar_bordered_fill(
                layers,
                1,
                euclid::rect(
                    usage_x,
                    header_y + 2.0 * dpi + usage_offset,
                    usage_w,
                    usage_h,
                ),
                (RADIUS * dpi).min(usage_h * 0.5),
                dpi.max(1.),
                usage_fill,
                sb.row_border,
            )?;
            if let Some((fraction, _, level)) = usage_band {
                // A thin meter along the button's foot, coloured like the
                // popup's bars: the accent while there is room, attention only
                // as the window runs out. It never sits under the label.
                let inset = dpi.max(1.) + 2.0 * dpi;
                let track_w = (usage_w - inset * 2.).max(0.);
                let track_h = (USAGE_BUTTON_METER_H * dpi).round().max(2.);
                let track_y = header_y + 2.0 * dpi + usage_offset + usage_h - inset - track_h;
                if track_w >= 2. {
                    self.sidebar_pill_fill(
                        layers,
                        1,
                        euclid::rect(usage_x + inset, track_y, track_w, track_h),
                        track_h * 0.5,
                        lerp_rgba(usage_fill, fg, USAGE_GAUGE_TRACK_MIX),
                    )?;
                    let fill_w = (track_w * fraction.clamp(0., 1.)).max(track_h);
                    self.sidebar_pill_fill(
                        layers,
                        1,
                        euclid::rect(usage_x + inset, track_y, fill_w, track_h),
                        track_h * 0.5,
                        sb.gauge_color(level),
                    )?;
                }
            }
            let usage_text_w = self
                .ui_text_width(
                    crate::termwindow::tgz_ui_text::UiFont::Regular,
                    &usage_label,
                )
                .min(usage_w);
            // Lifted by half the meter, so label and meter read as one unit.
            let meter_lift = if usage_band.is_some() {
                USAGE_BUTTON_METER_H * dpi * 0.5
            } else {
                0.
            };
            self.paint_text(
                layers,
                &usage_label,
                usage_x + (usage_w - usage_text_w) * 0.5,
                header_y + (header_h - cell_h) * 0.5 + usage_offset - meter_lift,
                usage_text_w + 1.,
                usage_fg,
                bg,
                false,
            )?;
            self.ui_items.push(UIItem {
                x: usage_x as usize,
                y: header_y as usize,
                width: usage_w as usize,
                height: header_h as usize,
                item_type: usage_type,
            });
        }

        // Agent rows below header.
        if collapsed {
            return Ok(());
        }

        let hovered_item = self
            .last_ui_item
            .as_ref()
            .map(|item| item.item_type.clone());
        let hover_fill = lerp_rgba(bg, fg, 0.12);

        let mut y = header_y + header_h;
        let mut visible_row_count = 0usize;
        for agent in agents.iter().skip(state_scroll_offset) {
            let key = agent.key();
            let is_expanded = expanded.as_ref() == Some(&key);
            let row_h = base_row_h;
            let detail_h = if is_expanded { metrics.detail_h } else { 0.0 };

            if y + row_h + detail_h > section_bottom {
                break;
            }
            visible_row_count += 1;

            // A detached agent (no pane bound) cannot be focused, so the row
            // reads dimmer and its click offers Resume instead.
            let detached = agent.is_detached();
            let display_status = agent.display_status(SystemTime::now());
            // Focus is the acknowledgement here too, so a row you have already
            // been taken to stops shouting.
            let attention = herd_attention_is_live(
                display_status.is_attention(),
                agent.pane_id,
                focused_active,
                attention_acked.contains(&key),
            );
            let row_fg = if detached { dim } else { fg };
            let row_type = UIItemType::SidebarAgentRow { key: key.clone() };
            let row_hovered = hovered_item.as_ref() == Some(&row_type);
            let selected = nav_active && selection.as_ref() == Some(&key);

            // Row background.
            let row_bg = if selected {
                lerp_rgba(bg, fg, 0.18)
            } else if row_hovered {
                hover_fill
            } else {
                bg
            };
            let row_rect = euclid::rect(section_x, y, section_w, row_h);
            self.filled_rectangle(layers, 0, row_rect, row_bg)?;
            if selected {
                // Inside the row, which runs edge to edge: the ring's outer
                // edge lands on the row's.
                let ring_in = 4.0 * dpi;
                self.paint_focus_ring(
                    layers,
                    0,
                    row_rect.inflate(-(ring_in + dpi), -ring_in),
                    (RADIUS * dpi).min(row_h * 0.5),
                    row_bg,
                )?;
            }
            // Keyboard cursor: a solid accent bar on the row's leading edge.
            if selected {
                let accent = if attention {
                    sb.attention
                } else {
                    srgb8_to_linear_tuple(agent.vendor_dot_color())
                };
                self.filled_rectangle(
                    layers,
                    1,
                    euclid::rect(section_x, y + 2.0 * dpi, 3.0 * dpi, row_h - 4.0 * dpi),
                    accent,
                )?;
            }
            let text_y = y + (row_h - cell_h) * 0.5;

            // Per-row chevron. Expanding is its own target so that clicking
            // the row itself can do the useful thing (focus the agent).
            let chevron_w = cell_w.max(8.0 * dpi);
            let chevron_type = UIItemType::SidebarAgentRowChevron { key: key.clone() };
            self.paint_text(
                layers,
                if is_expanded { "▾" } else { "▸" },
                section_x + pad,
                text_y,
                chevron_w,
                if hovered_item.as_ref() == Some(&chevron_type) {
                    fg
                } else {
                    dim
                },
                row_bg,
                false,
            )?;

            // Status dot.
            let dot_x = section_x + pad + chevron_w + 6.0 * dpi;
            let dot_y = y + row_h * 0.5;
            let dot_rect = euclid::rect(dot_x - 4.0 * dpi, dot_y - 4.0 * dpi, 8.0 * dpi, 8.0 * dpi);
            let dot_fill = if attention {
                sb.attention
            } else {
                srgb8_to_linear_tuple(agent.vendor_dot_color())
            };
            // Attention rows keep their static pip untouched (early-out below);
            // only a row genuinely `Working` gains motion, breathing the same
            // way a bound pane's tab-row dot does.
            let dot_fill =
                match self.agent_herd_dot_pulse(display_status == HerdDisplayStatus::Working) {
                    Some(phase) => lerp_rgba(row_bg, dot_fill, 0.55 + 0.45 * phase.clamp(0., 1.)),
                    None => dot_fill,
                };
            self.filled_rectangle(layers, 1, dot_rect, dot_fill)?;
            if attention {
                let attention_rect =
                    euclid::rect(dot_x + 3.0 * dpi, dot_y - 2.0 * dpi, 4.0 * dpi, 4.0 * dpi);
                // A lightened cast of the same attention colour, so the pip
                // stays legible on top of the dot in any theme.
                let pip = lerp_rgba(sb.attention, srgb8_to_linear(0xff, 0xff, 0xff), 0.45);
                self.filled_rectangle(layers, 1, attention_rect, pip)?;
            }

            // Name on the left, project on the right, in disjoint column
            // budgets: both are painted into the same row, and glyphs
            // composite instead of erasing, so overlapping regions double-strike.
            let name_x = dot_x + 10.0 * dpi;
            let content_right = section_x + section_w - pad;
            let content_cols = chrome_text_cols((content_right - name_x).max(0.), cell_w_cols);
            let tokens = if self.config.agent_ui.section.show_tokens {
                herd_agent_tokens(agent)
            } else {
                None
            };
            let project = herd_row_trailing_label(&agent.project_label(), tokens, content_cols);
            let (name_cols, project_cols) =
                herd_row_columns(content_cols, unicode_column_width(&project, None));

            let name = format!("{} {}", agent.vendor_glyph(), agent.name);
            self.paint_text(
                layers,
                &truncate_with_ellipsis(&name, name_cols),
                name_x,
                text_y,
                name_cols as f32 * cell_w,
                row_fg,
                row_bg,
                true,
            )?;

            if project_cols > 0 {
                let project_w = project_cols as f32 * cell_w;
                self.paint_text(
                    layers,
                    &truncate_with_ellipsis(&project, project_cols),
                    content_right - project_w,
                    text_y,
                    project_w,
                    dim,
                    row_bg,
                    false,
                )?;
            }

            // The row activates the agent; pushed before the chevron so the
            // reverse hit-test walk gives the chevron its own pixels.
            self.ui_items.push(UIItem {
                x: hit_x as usize,
                y: y as usize,
                width: hit_w as usize,
                height: row_h as usize,
                item_type: row_type,
            });
            let chevron_hit_x = (section_x + pad).clamp(hit_x, hit_x + hit_w);
            self.ui_items.push(UIItem {
                x: chevron_hit_x as usize,
                y: y as usize,
                width: (chevron_w + 4.0 * dpi).min((hit_x + hit_w - chevron_hit_x).max(0.))
                    as usize,
                height: row_h as usize,
                item_type: chevron_type,
            });

            // Expanded detail view. A zero-height detail (the section ran out
            // of room) must not register hit regions: `y` advances by
            // `row_h + detail_h`, so they would land on the *next* row and,
            // being pushed later, win the reverse hit-test walk.
            if is_expanded && detail_h > 0.0 {
                let detail_y = y + row_h;
                let detail_rect = euclid::rect(section_x, detail_y, section_w, detail_h);
                self.filled_rectangle(layers, 0, detail_rect, bg)?;

                let detail_x = name_x;
                let detail_w = (section_x + section_w - pad - detail_x).max(0.);
                let detail_cols = chrome_text_cols(detail_w, cell_w_cols);
                let mut detail_line_y = detail_y + pad;

                // Status + model line. "detached" is part of the status because
                // it is what explains why Focus is missing.
                let status_label = display_status.label();
                let model_text = agent.model.as_deref().unwrap_or("");
                let mut status_line = status_label.to_string();
                if !model_text.is_empty() {
                    status_line = format!("{status_line} \u{b7} {model_text}");
                }
                if let Some(started_at) = agent.started_at {
                    if let Ok(age) = SystemTime::now().duration_since(started_at) {
                        status_line = format!("{status_line} \u{b7} {}", format_elapsed(age));
                    }
                }
                if detached {
                    status_line = format!("{status_line} \u{b7} detached");
                }
                self.paint_text(
                    layers,
                    &truncate_with_ellipsis(&status_line, detail_cols),
                    detail_x,
                    detail_line_y,
                    detail_w,
                    fg,
                    bg,
                    false,
                )?;
                detail_line_y += cell_h + 2.0 * dpi;

                // Project root line. The tail of a path is the informative
                // part, so elide from the head: "\u{2026}/Documents/tgzterminal".
                if let Some(ref root) = agent.project_root {
                    const FOLDER_PREFIX: &str = "\u{1f4c1} ";
                    let prefix_cols = unicode_column_width(FOLDER_PREFIX, None);
                    let root_text = format!(
                        "{FOLDER_PREFIX}{}",
                        elide_path_head(
                            &root.display().to_string(),
                            detail_cols.saturating_sub(prefix_cols)
                        )
                    );
                    self.paint_text(
                        layers,
                        &root_text,
                        detail_x,
                        detail_line_y,
                        detail_w,
                        dim,
                        bg,
                        false,
                    )?;
                    detail_line_y += cell_h + 2.0 * dpi;
                }

                // Activity headline: the transcript parser already removes
                // prompts and keeps only useful tool/prose events.
                if self.config.agent_ui.section.show_activity {
                    if let Some(ref activity) = agent.activity {
                        if let Some((when, text)) =
                            activity.headline(agent.status, SystemTime::now())
                        {
                            let activity_text = format!("{when}: {text}");
                            self.paint_text(
                                layers,
                                &truncate_with_ellipsis(&activity_text, detail_cols),
                                detail_x,
                                detail_line_y,
                                detail_w,
                                dim,
                                bg,
                                false,
                            )?;
                            detail_line_y += cell_h + 2.0 * dpi;
                        }
                    }
                }

                if self.config.agent_ui.section.show_activity {
                    if let Some(reason) = agent.blocked_reason.as_deref() {
                        let text = format!("attention: {reason}");
                        self.paint_text(
                            layers,
                            &truncate_with_ellipsis(&text, detail_cols),
                            detail_x,
                            detail_line_y,
                            detail_w,
                            sb.attention,
                            bg,
                            false,
                        )?;
                        detail_line_y += cell_h + 2.0 * dpi;
                    }
                }

                if self.config.agent_ui.section.show_activity {
                    if let Some(branch) = agent.git_branch.as_deref().filter(|b| !b.is_empty()) {
                        let text = format!("branch: {branch}");
                        self.paint_text(
                            layers,
                            &truncate_with_ellipsis(&text, detail_cols),
                            detail_x,
                            detail_line_y,
                            detail_w,
                            dim,
                            bg,
                            false,
                        )?;
                        detail_line_y += cell_h + 2.0 * dpi;
                    }
                }

                if self.config.agent_ui.section.show_tokens
                    && (agent.input_tokens.is_some()
                        || agent.output_tokens.is_some()
                        || agent.cost.is_some())
                {
                    let mut parts = Vec::new();
                    if let Some(value) = agent.input_tokens {
                        parts.push(format!("in {}", compact_count(value)));
                    }
                    if let Some(value) = agent.output_tokens {
                        parts.push(format!("out {}", compact_count(value)));
                    }
                    if let Some(cost) = agent.cost.as_deref() {
                        parts.push(cost.to_string());
                    }
                    let text = format!("tokens: {}", parts.join(" · "));
                    self.paint_text(
                        layers,
                        &truncate_with_ellipsis(&text, detail_cols),
                        detail_x,
                        detail_line_y,
                        detail_w,
                        dim,
                        bg,
                        false,
                    )?;
                    detail_line_y += cell_h + 2.0 * dpi;
                }

                if self.config.agent_ui.section.show_activity && !agent.subagents.is_empty() {
                    // The same test that decides whether the row animates, so
                    // the count cannot claim work the ring does not show.
                    let now = std::time::SystemTime::now();
                    let working = agent
                        .subagents
                        .iter()
                        .filter(|sub| crate::agent_herd::subagent_is_working(sub, now))
                        .count();
                    let blocked = agent
                        .subagents
                        .iter()
                        .filter(|sub| sub.status == HerdStatus::Blocked)
                        .count();
                    let text = if blocked > 0 {
                        format!(
                            "subagents: {} · {} working · {} need attention",
                            agent.subagents.len(),
                            working,
                            blocked
                        )
                    } else {
                        format!("subagents: {} · {} working", agent.subagents.len(), working)
                    };
                    self.paint_text(
                        layers,
                        &truncate_with_ellipsis(&text, detail_cols),
                        detail_x,
                        detail_line_y,
                        detail_w,
                        dim,
                        bg,
                        false,
                    )?;
                    detail_line_y += cell_h + 2.0 * dpi;
                }

                // Subagent tree: a flat, depth-indented walk. Clipped to a sane
                // cap; an over-long tree gets a trailing "… N more" line.
                if self.config.agent_ui.section.show_activity && !agent.subagents.is_empty() {
                    if let Some(activity) = agent.activity.as_ref() {
                        let mut flat = Vec::new();
                        flatten_subagent_nodes(&activity.subagent_tree, &mut flat);
                        let visible: &[_] = if flat.len() > SUBAGENT_TREE_MAX_VISIBLE {
                            &flat[..SUBAGENT_TREE_MAX_VISIBLE]
                        } else {
                            &flat[..]
                        };
                        for node in visible {
                            let indent_cols = (node.depth as usize).min(4) * 2;
                            let indent_w = indent_cols as f32 * cell_w;
                            let dot_color = subagent_status_color(node.status);
                            let dot_x = detail_x + indent_w + 3.0 * dpi;
                            let dot_y = detail_line_y + cell_h * 0.5;
                            self.filled_rectangle(
                                layers,
                                1,
                                euclid::rect(
                                    dot_x - 3.0 * dpi,
                                    dot_y - 3.0 * dpi,
                                    6.0 * dpi,
                                    6.0 * dpi,
                                ),
                                srgb8_to_linear(dot_color.0, dot_color.1, dot_color.2),
                            )?;
                            let mut label = format!("{} {}", node.agent_type, node.description);
                            if let Some(last) = node.events.last() {
                                label.push_str(&format!(" — {}", last.display_text()));
                            }
                            let budget = (detail_w - indent_w - 8.0 * dpi).max(0.);
                            let budget_cols = chrome_text_cols(budget, cell_w_cols);
                            self.paint_text(
                                layers,
                                &truncate_with_ellipsis(&label, budget_cols),
                                detail_x + indent_w + 8.0 * dpi,
                                detail_line_y,
                                budget,
                                dim,
                                bg,
                                false,
                            )?;
                            detail_line_y += cell_h + 2.0 * dpi;
                        }
                        if flat.len() > SUBAGENT_TREE_MAX_VISIBLE {
                            let more = flat.len() - SUBAGENT_TREE_MAX_VISIBLE;
                            self.paint_text(
                                layers,
                                &format!("… {more} more subagents"),
                                detail_x + 8.0 * dpi,
                                detail_line_y,
                                detail_w - 8.0 * dpi,
                                dim,
                                bg,
                                false,
                            )?;
                            detail_line_y += cell_h + 2.0 * dpi;
                        }
                    }
                }

                // Action buttons, left to right along the last detail line.
                // These replace an unlabelled, invisible hit box that only the
                // code knew about.
                let mut button_x = detail_x;
                let button_h = cell_h + 4.0 * dpi;
                let button_y = (detail_y + detail_h - pad - button_h)
                    .max(detail_line_y.min(detail_y + detail_h - button_h));
                for action in agent_row_actions(agent, self.config.agent_ui.show_stop) {
                    let label = action.label();
                    let label_cols = unicode_column_width(label, None);
                    let button_w = label_cols as f32 * cell_w + 8.0 * dpi;
                    if button_x + button_w > section_x + section_w - pad {
                        break;
                    }
                    let button_type = UIItemType::SidebarAgentAction {
                        key: key.clone(),
                        action,
                    };
                    let hovered = hovered_item.as_ref() == Some(&button_type);
                    self.filled_rectangle(
                        layers,
                        0,
                        euclid::rect(button_x, button_y, button_w, button_h),
                        if hovered {
                            hover_fill
                        } else {
                            lerp_rgba(bg, fg, 0.06)
                        },
                    )?;
                    self.paint_text(
                        layers,
                        label,
                        button_x + 4.0 * dpi,
                        button_y + (button_h - cell_h) * 0.5,
                        label_cols as f32 * cell_w,
                        if hovered { fg } else { dim },
                        if hovered {
                            hover_fill
                        } else {
                            lerp_rgba(bg, fg, 0.06)
                        },
                        false,
                    )?;
                    let button_hit_x = button_x.clamp(hit_x, hit_x + hit_w);
                    self.ui_items.push(UIItem {
                        x: button_hit_x as usize,
                        y: button_y as usize,
                        width: button_w.min((hit_x + hit_w - button_hit_x).max(0.)) as usize,
                        height: button_h as usize,
                        item_type: button_type,
                    });
                    button_x += button_w + 4.0 * dpi;
                }
            }

            y += row_h + detail_h + 2.0 * dpi;
        }

        // Right-click action menu: laid out here, where the section's geometry
        // is known, and painted with the other menus so it floats above them.
        {
            let menu_key = self.agent_herd_state.borrow().context_menu.clone();
            let menu = menu_key.and_then(|key| {
                let agent = agents.iter().find(|a| a.key() == key)?;
                let actions = agent_row_actions(agent, self.config.agent_ui.show_stop);
                if actions.is_empty() {
                    return None;
                }
                // Widen the menu to fit the longest label so nothing is
                // silently truncated; cap at the section width.
                let max_label_cols = actions
                    .iter()
                    .map(|a| unicode_column_width(a.label(), None))
                    .max()
                    .unwrap_or(0);
                let min_menu_w = max_label_cols as f32 * cell_w + 24.0 * dpi;
                let width = (section_w - pad * 2.0).max(min_menu_w).min(section_w);
                Some(crate::termwindow::AgentRowMenuLayout {
                    key,
                    actions,
                    x: section_x + pad,
                    // Grows upward from the section's top, off the footer.
                    y: header_y,
                    width,
                })
            });
            self.agent_row_menu_layout = menu;
        }

        let mut state = self.agent_herd_state.borrow_mut();
        state.visible_rows = visible_row_count;
        drop(state);

        Ok(())
    }

    /// The agent row's right-click menu, as the section last laid it out.
    /// Painted by the shared dropdown; Stop goes last, under a divider, like
    /// the closing rows of every other menu.
    pub(crate) fn paint_agent_row_menu(
        &mut self,
        layers: &mut TripleLayerQuadAllocator,
    ) -> anyhow::Result<()> {
        // Taken so a sidebar that stopped painting the section takes its menu
        // with it.
        let Some(menu) = self.agent_row_menu_layout.take() else {
            return Ok(());
        };
        let dpi = (self.dimensions.dpi as f32 / 96.).clamp(1., 2.5);
        let rows: Vec<SidebarDropdownRow> = agent_row_menu_order(&menu.actions)
            .into_iter()
            .map(|(action, divider_above)| SidebarDropdownRow {
                label: action.label().to_string(),
                dot_color: None,
                checkbox: None,
                divider_above,
                indent: false,
                trailing_chevron: false,
                trailing_hint: None,
                widget: None,
                inert: false,
                item_type: UIItemType::SidebarAgentAction {
                    key: menu.key.clone(),
                    action,
                },
            })
            .collect();
        self.paint_sidebar_dropdown(
            layers,
            menu.x,
            menu.y,
            menu.width / dpi,
            false,
            &rows,
            None,
            None,
            0,
        )
    }

    /// Paint the sidebar auto-hide toggle button into `rect` and register its
    /// hit region. The icon (a "rail + panel" glyph) is filled/accented when
    /// auto-hide is ON and dimmed when OFF, so the button reflects current state.
    /// Paints the auto-hide toggle's background box and registers its hit
    /// region. Returns the background color it used so the caller can draw a
    /// centered glyph on top that blends against the same fill. The glyph
    /// itself is drawn at the call site (where the `render_text` closure is in
    /// scope); this method owns only the box.
    fn paint_sidebar_autohide_toggle(
        &mut self,
        layers: &mut TripleLayerQuadAllocator,
        rect: RectF,
        dpi_scale: f32,
        hovered_item: &Option<UIItemType>,
        left_pressed: bool,
        surface: LinearRgba,
        inactive_fg: LinearRgba,
        hover_fill: LinearRgba,
        pressed_fill: LinearRgba,
    ) -> anyhow::Result<LinearRgba> {
        let item_type = UIItemType::SidebarAutoHideToggle;
        let hovered = hovered_item.as_ref() == Some(&item_type);
        let pressed = left_pressed && hovered && self.pressed_ui_item.as_ref() == Some(&item_type);

        let bg = if pressed {
            pressed_fill
        } else if hovered {
            hover_fill
        } else {
            lerp_rgba(surface, inactive_fg, 0.07)
        };
        let offset = if pressed { 1. } else { 0. };
        let box_rect = euclid::rect(
            rect.min_x(),
            rect.min_y() + offset,
            rect.size.width,
            rect.size.height,
        );
        let radius = (RADIUS * dpi_scale).min(box_rect.size.height * 0.5);
        self.sidebar_rounded_fill(layers, 1, box_rect, radius, bg)?;

        self.ui_items.push(UIItem {
            x: rect.min_x() as usize,
            y: rect.min_y() as usize,
            width: rect.size.width as usize,
            height: rect.size.height as usize,
            item_type,
        });
        Ok(bg)
    }

    /// Rounded fill carrying a hairline border, the modernised chip treatment.
    fn sidebar_bordered_fill(
        &self,
        layers: &mut TripleLayerQuadAllocator,
        layer_num: usize,
        rect: RectF,
        radius: f32,
        stroke: f32,
        fill: LinearRgba,
        border: LinearRgba,
    ) -> anyhow::Result<()> {
        self.sidebar_rounded_fill(layers, layer_num, rect, radius, border)?;
        self.sidebar_rounded_fill(
            layers,
            layer_num,
            deflate_rect(rect, stroke),
            (radius - stroke).max(0.),
            fill,
        )
    }

    /// The panel of a floating menu: an opaque fill with a hairline border and
    /// a soft shadow. Every menu paints through this on the layer
    /// [`Self::paint_menus`] gives it, so nothing below can show through.
    ///
    /// The shadow is flat strips with its corners left out: corner sprites
    /// ignore a colour's alpha, and there is no blur primitive to soften them.
    fn paint_menu_surface(
        &self,
        layers: &mut TripleLayerQuadAllocator,
        rect: RectF,
        fill: LinearRgba,
        border: LinearRgba,
    ) -> anyhow::Result<()> {
        let dpi_scale = (self.dimensions.dpi as f32 / 96.).clamp(1., 2.5);
        let radius = (MENU_RADIUS * dpi_scale).min(rect.height() * 0.5);
        let step = (1.5 * dpi_scale).round().max(1.);
        // Light from above: the shadow falls further below the menu than above.
        let drop = step;
        for (i, alpha) in MENU_SHADOW_ALPHAS.iter().enumerate() {
            let color = LinearRgba::with_components(0., 0., 0., *alpha);
            let near = i as f32 * step;
            let inset = (radius - near).max(0.);
            let x = rect.min_x() + inset;
            let y = rect.min_y() + inset;
            let w = (rect.width() - inset * 2.).max(0.);
            let h = (rect.height() - inset * 2.).max(0.);
            let strips = [
                euclid::rect(x, rect.min_y() - near - step + drop, w, step),
                euclid::rect(x, rect.max_y() + near + drop, w, step),
                euclid::rect(rect.min_x() - near - step, y + drop, step, h),
                euclid::rect(rect.max_x() + near, y + drop, step, h),
            ];
            for strip in strips {
                self.filled_rectangle(layers, 0, strip, color)?;
            }
        }
        self.sidebar_bordered_fill(
            layers,
            1,
            rect,
            radius,
            (1. * dpi_scale).max(1.),
            opaque(fill),
            opaque(border),
        )
    }

    /// Whether any of the fork's floating menus is open.
    pub(crate) fn any_floating_menu_open(&self) -> bool {
        self.pane_copy_menu.is_some()
            || self.agent_launch_menu.is_some()
            || self.sessions_menu.is_some()
            || self.new_tab_menu.is_some()
            || self.close_tab_menu.is_some()
            || self.sidebar_context_menu.is_some()
            || self.sidebar_swatch.is_some()
            || self.ssh_launch_menu.is_some()
            || self.usage_menu.is_some()
            || self
                .agent_herd_state
                .try_borrow()
                .map_or(false, |state| state.context_menu.is_some())
            || self.file_tree_menu_open()
    }

    /// The tooltip of the icon control the pointer rests on; see
    /// `tgz_tooltip`. Painted last among the floating surfaces. It registers
    /// no hit item, so it never takes a click from what it covers.
    /// The first key bound to `action`, as the chrome shows keys (`⌘T`,
    /// or `Ctrl-Shift-T` without Apple symbols), or `None` when none is.
    pub(crate) fn shortcut_text(
        &self,
        action: &config::keyassignment::KeyAssignment,
    ) -> Option<String> {
        // Several keys can do one thing (new tab: ⌘T and Ctrl+Shift+T on a
        // mac): show the simplest, the platform's own modifier first.
        let (key, mods) = self
            .input_map
            .locate_app_wide_key_assignment(action)
            .into_iter()
            .min_by_key(|(_, mods)| {
                let platform = if cfg!(target_os = "macos") {
                    ::window::Modifiers::SUPER
                } else {
                    ::window::Modifiers::CTRL
                };
                (mods.bits().count_ones(), !mods.contains(platform))
            })?;
        let rendering = self.config.ui_key_cap_rendering;
        let separator = if rendering == ::window::UIKeyCapRendering::AppleSymbols {
            ""
        } else {
            "-"
        };
        let mut text = mods.to_string_with_separator(::window::ModifierToStringArgs {
            separator,
            want_none: false,
            ui_key_cap_rendering: Some(rendering),
        });
        if !text.is_empty() {
            text.push_str(separator);
        }
        text.push_str(&crate::inputmap::ui_key(&key, rendering));
        Some(text)
    }

    pub(crate) fn paint_chrome_tooltip(
        &mut self,
        layers: &mut TripleLayerQuadAllocator,
    ) -> anyhow::Result<()> {
        use crate::termwindow::tgz_tooltip::{
            advance_hover, chrome_tooltip, tooltip_origin, TooltipPhase,
        };
        let under_pointer = self.last_ui_item.clone();
        let blocked = !self.current_mouse_buttons.is_empty() || self.any_floating_menu_open();
        let (hover, phase) = advance_hover(
            self.chrome_tooltip_hover.take(),
            under_pointer.as_ref().map(|item| &item.item_type),
            blocked,
            Instant::now(),
        );
        self.chrome_tooltip_hover = hover;
        match phase {
            TooltipPhase::Hidden => return Ok(()),
            TooltipPhase::Waiting(due) => {
                let mut animation = self.has_animation.borrow_mut();
                if animation.map_or(true, |at| at > due) {
                    *animation = Some(due);
                }
                return Ok(());
            }
            TooltipPhase::Shown => {}
        }
        let Some(item) = under_pointer else {
            return Ok(());
        };
        let Some(tooltip) = chrome_tooltip(&item.item_type) else {
            return Ok(());
        };

        let shortcut = tooltip
            .action
            .as_ref()
            .and_then(|action| self.shortcut_text(action));
        let text = match shortcut {
            Some(keys) => format!("{}  {keys}", tooltip.label),
            None => tooltip.label.to_string(),
        };

        let dpi_scale = (self.dimensions.dpi as f32 / 96.).clamp(1., 2.5);
        let cell_w = self.render_metrics.cell_size.width as f32;
        let cell_h = self.render_metrics.cell_size.height as f32;
        let pad_x = 8. * dpi_scale;
        let pad_y = 4. * dpi_scale;
        let text_w = unicode_column_width(&text, None) as f32 * cell_w;
        let size = (text_w + pad_x * 2., cell_h + pad_y * 2.);
        let (x, y) = tooltip_origin(
            (
                item.x as f32,
                item.y as f32,
                item.width as f32,
                item.height as f32,
            ),
            size,
            (
                self.dimensions.pixel_width as f32,
                self.dimensions.pixel_height as f32,
            ),
            FLOAT_GAP,
        );
        let sb = self.sidebar_palette();
        let bg = opaque(sb.row_fill);
        self.paint_menu_surface(
            layers,
            euclid::rect(x, y, size.0, size.1),
            bg,
            sb.menu_border,
        )?;
        self.paint_text(
            layers,
            &text,
            x + pad_x,
            y + pad_y,
            text_w + 0.5,
            sb.text_active,
            bg,
            false,
        )
    }

    /// The active tab's rail, as a two-colour vertical ramp.
    ///
    /// The ramp is quantised into [`RAIL_GRADIENT_BANDS`] flat quads because
    /// there is no gradient primitive in this renderer; the rounded silhouette
    /// is laid down once underneath so the bands never have to reproduce it.
    /// `breathe` scales the whole rail against `behind` rather than using an
    /// alpha, so the rail can never blend with whatever it happens to overlap.
    fn paint_active_rail(
        &self,
        layers: &mut TripleLayerQuadAllocator,
        layer_num: usize,
        rect: RectF,
        ring: RingColors,
        behind: LinearRgba,
        breathe: f32,
    ) -> anyhow::Result<()> {
        let h = rect.size.height;
        let w = rect.size.width;
        if !(h > 0. && w > 0.) {
            return Ok(());
        }
        let shade = |t: f32| lerp_rgba(behind, lerp_rgba(ring.a, ring.b, t), breathe);
        let r = w * 0.5;
        self.sidebar_pill_fill(layers, layer_num, rect, r, shade(0.5))?;

        let inner_y = rect.min_y() + r;
        let inner_h = (h - 2. * r).max(0.);
        if inner_h <= 0. {
            return Ok(());
        }
        let step = inner_h / RAIL_GRADIENT_BANDS as f32;
        for band in 0..RAIL_GRADIENT_BANDS {
            let top = inner_y + band as f32 * step;
            let t = ((top + step * 0.5) - rect.min_y()) / h;
            self.filled_rectangle(
                layers,
                layer_num,
                euclid::rect(rect.min_x(), top, w, step),
                shade(t),
            )?;
        }
        Ok(())
    }

    /// The working-agent throbber: a continuous hairline with two rotating arcs
    /// riding on top of it, as the mockup layers them.
    ///
    /// The arcs are traced onto the four straight spans only. `filled_rectangle`
    /// is the primitive here because it takes an `f32` rect directly, where
    /// `poly_quad` truncates its cell size to `isize` and can hand the glyph
    /// cache a zero-sized bitmap under fractional DPI; a square segment parked
    /// on a rounded corner would also square that corner off. The hairline
    /// underneath is what carries the ring around the corners.
    fn paint_agent_working_ring(
        &self,
        layers: &mut TripleLayerQuadAllocator,
        layer_num: usize,
        rect: RectF,
        radius: f32,
        ring: RingColors,
        behind: LinearRgba,
        stroke: f32,
        phase: f32,
    ) -> anyhow::Result<()> {
        let w = rect.size.width;
        let h = rect.size.height;
        if w <= 2. * stroke || h <= 2. * stroke {
            return Ok(());
        }
        let hairline = (stroke * 0.5).max(1.);
        let blend = lerp_rgba(ring.a, ring.b, 1. - (2. * phase - 1.).abs());
        // The continuous under-ring the arcs ride on. The arcs must fade into
        // *this*, not into the row: fading them to `behind` painted the
        // under-ring out as they thinned, and the tiles below the visibility
        // threshold were skipped entirely, leaving it exposed at full strength
        // exactly where the ring should be faintest -- a bright pip sitting in
        // the middle of the gap, drifting around the row with the sweep.
        let under = lerp_rgba(behind, blend, 0.5);
        self.sidebar_bordered_fill(layers, layer_num, rect, radius, hairline, behind, under)?;

        let inset = stroke * 0.5;
        let outline = throbber_outline(rect, radius, stroke);
        let Some(turns) = throbber_outline_turns(&outline) else {
            return Ok(());
        };
        for (index, (px, py)) in outline.iter().enumerate() {
            self.filled_rectangle(
                layers,
                layer_num,
                euclid::rect(px - inset, py - inset, stroke, stroke),
                throbber_tile_color(ring, under, turns[index], phase),
            )?;
        }
        Ok(())
    }

    /// The one-shot ring played when an agent stops working, and the quiet
    /// hairline it settles into once `intensity` is `None`.
    fn paint_agent_resolve_ring(
        &self,
        layers: &mut TripleLayerQuadAllocator,
        layer_num: usize,
        rect: RectF,
        radius: f32,
        ring: RingColors,
        behind: LinearRgba,
        stroke: f32,
        intensity: Option<f32>,
    ) -> anyhow::Result<()> {
        // A ripple, not a border: the ring swells outward and thins away to
        // nothing, so the eye reads one departing pulse. The previous shape
        // shrank inward and then parked at a fixed 0.55 forever, which is why
        // it registered as a permanent outline rather than as motion.
        let (grow, strength) = match intensity {
            Some(intensity) => {
                let t = 1. - intensity.clamp(0., 1.);
                let swell = (t * std::f32::consts::PI).sin();
                (t * DONE_RING_GROW_PX, swell)
            }
            // What remains once the pulse has gone: present enough to mark the
            // row as finished, far too faint to read as a border.
            None => (0., DONE_RING_SETTLED_STRENGTH),
        };
        if strength <= 0.01 {
            return Ok(());
        }
        let outer = euclid::rect(
            rect.min_x() - grow,
            rect.min_y() - grow,
            rect.size.width + 2. * grow,
            rect.size.height + 2. * grow,
        );
        self.sidebar_bordered_fill(
            layers,
            layer_num,
            outer,
            radius + grow,
            stroke,
            behind,
            lerp_rgba(behind, ring.done, strength),
        )
    }

    /// The standing outline on a row whose agent is blocked on the user.
    ///
    /// Deliberately frame-free: no phase, no `schedule_sidebar_frame`. A row can
    /// sit here for hours, so anything animated would keep a whole window
    /// repainting for as long as the user ignores it. Motion has already had its
    /// turn by this point — the throbber and the departing ripple both ran — and
    /// what is left to say is a fact, not an event.
    fn paint_agent_waiting_glow(
        &self,
        layers: &mut TripleLayerQuadAllocator,
        layer_num: usize,
        rect: RectF,
        radius: f32,
        ring: RingColors,
        behind: LinearRgba,
        stroke: f32,
    ) -> anyhow::Result<()> {
        self.sidebar_bordered_fill(
            layers,
            layer_num,
            rect,
            radius,
            stroke,
            behind,
            lerp_rgba(behind, ring.waiting, WAITING_GLOW_STRENGTH),
        )
    }

    /// The keyboard focus ring around `rect`: two pixels of the focus colour,
    /// two pixels clear of it. Drawn as a fill with `behind` punched back
    /// into its middle, so it goes on a layer *under* whatever it surrounds,
    /// or before that thing's own fill on the same layer.
    pub(crate) fn paint_focus_ring(
        &self,
        layers: &mut TripleLayerQuadAllocator,
        layer_num: usize,
        rect: RectF,
        radius: f32,
        behind: LinearRgba,
    ) -> anyhow::Result<()> {
        let dpi_scale = (self.dimensions.dpi as f32 / 96.).clamp(1., 2.5);
        let stroke = (2. * dpi_scale).round().max(2.);
        let gap = (2. * dpi_scale).round().max(1.);
        let color = self.sidebar_palette().focus_ring;
        self.sidebar_rounded_fill(
            layers,
            layer_num,
            rect.inflate(gap + stroke, gap + stroke),
            radius + gap + stroke,
            color,
        )?;
        self.sidebar_rounded_fill(
            layers,
            layer_num,
            rect.inflate(gap, gap),
            radius + gap,
            behind,
        )
    }

    pub(crate) fn sidebar_rounded_fill(
        &self,
        layers: &mut TripleLayerQuadAllocator,
        layer_num: usize,
        rect: RectF,
        radius: f32,
        color: LinearRgba,
    ) -> anyhow::Result<()> {
        if !rect.origin.x.is_finite()
            || !rect.origin.y.is_finite()
            || !rect.size.width.is_finite()
            || !rect.size.height.is_finite()
        {
            return Ok(());
        }
        let r = sidebar_rounded_corner_radius(rect, radius);
        // poly_quad converts the corner size to integer pixels before creating
        // its bitmap. Keep subpixel corners on the rectangle path so a small
        // transient window cannot become a zero-sized custom glyph.
        if r < 1.0 {
            self.filled_rectangle(layers, layer_num, rect, color)?;
            return Ok(());
        }

        let x = rect.min_x();
        let y = rect.min_y();
        let w = rect.size.width;
        let h = rect.size.height;

        // Overlap adjacent pieces by up to 1px so fractional-pixel edges (and
        // the corner sprite's floored `r as isize` cell) never leave a hairline
        // of the layer beneath showing through as a seam. On the collapsed rail
        // the layer under an opaque tab pill is the dark window, so an
        // uncovered seam reads as a dark line straight across the icon box.
        // Colors here are opaque, so overlapping is idempotent (no double-blend).
        let o = 1.0_f32.min(r);
        // Full-width middle band, extended to overlap both end caps vertically.
        self.filled_rectangle(
            layers,
            layer_num,
            euclid::rect(x, y + r - o, w, (h - 2.0 * (r - o)).max(0.0)),
            color,
        )?;
        // Top + bottom caps, widened to overlap the corner discs horizontally.
        self.filled_rectangle(
            layers,
            layer_num,
            euclid::rect(x + r - o, y, (w - 2.0 * (r - o)).max(0.0), r),
            color,
        )?;
        self.filled_rectangle(
            layers,
            layer_num,
            euclid::rect(x + r - o, y + h - r, (w - 2.0 * (r - o)).max(0.0), r),
            color,
        )?;

        let underline_height = 1;
        self.poly_quad(
            layers,
            layer_num,
            euclid::point2(x, y),
            TOP_LEFT_ROUNDED_CORNER,
            underline_height,
            euclid::size2(r, r),
            color,
        )?;
        self.poly_quad(
            layers,
            layer_num,
            euclid::point2(x + w - r, y),
            TOP_RIGHT_ROUNDED_CORNER,
            underline_height,
            euclid::size2(r, r),
            color,
        )?;
        self.poly_quad(
            layers,
            layer_num,
            euclid::point2(x, y + h - r),
            BOTTOM_LEFT_ROUNDED_CORNER,
            underline_height,
            euclid::size2(r, r),
            color,
        )?;
        self.poly_quad(
            layers,
            layer_num,
            euclid::point2(x + w - r, y + h - r),
            BOTTOM_RIGHT_ROUNDED_CORNER,
            underline_height,
            euclid::size2(r, r),
            color,
        )?;
        Ok(())
    }

    pub(crate) fn sidebar_pill_fill(
        &self,
        layers: &mut TripleLayerQuadAllocator,
        layer_num: usize,
        rect: RectF,
        radius: f32,
        color: LinearRgba,
    ) -> anyhow::Result<()> {
        let r = radius
            .min(rect.size.width * 0.5)
            .min(rect.size.height * 0.5)
            .max(0.0);
        if r <= 0.5 {
            self.filled_rectangle(layers, layer_num, rect, color)?;
            return Ok(());
        }

        let x = rect.min_x();
        let y = rect.min_y();
        let w = rect.size.width;
        let h = rect.size.height;
        if h > 2.0 * r {
            self.filled_rectangle(
                layers,
                layer_num,
                euclid::rect(x, y + r, w, h - 2.0 * r),
                color,
            )?;
        }

        let cap_rows = r.ceil() as usize;
        for row in 0..cap_rows {
            let row_f = row as f32 + 0.5;
            let dy = (r - row_f).max(0.0);
            let inset = (r - (r * r - dy * dy).max(0.0).sqrt()).ceil();
            let strip_w = (w - inset * 2.0).max(1.0);
            self.filled_rectangle(
                layers,
                layer_num,
                euclid::rect(x + inset, y + row as f32, strip_w, 1.0),
                color,
            )?;
            self.filled_rectangle(
                layers,
                layer_num,
                euclid::rect(x + inset, y + h - row as f32 - 1.0, strip_w, 1.0),
                color,
            )?;
        }

        Ok(())
    }
}

fn subagent_status_color(status: crate::agent_herd::HerdStatus) -> (u8, u8, u8) {
    match status {
        crate::agent_herd::HerdStatus::Blocked => (240, 184, 66),
        crate::agent_herd::HerdStatus::Working => (120, 200, 120),
        crate::agent_herd::HerdStatus::Idle => (150, 150, 150),
        crate::agent_herd::HerdStatus::Done => (110, 110, 110),
        crate::agent_herd::HerdStatus::Unknown => (130, 130, 130),
    }
}

fn compact_count(value: u64) -> String {
    match value {
        value if value >= 1_000_000 => format!("{:.1}m", value as f64 / 1_000_000.0),
        value if value >= 1_000 => format!("{:.1}k", value as f64 / 1_000.0),
        value => value.to_string(),
    }
}

fn format_elapsed(duration: Duration) -> String {
    let seconds = duration.as_secs();
    match seconds {
        0..=59 => format!("{seconds}s"),
        60..=3599 => format!("{}m", seconds / 60),
        _ => format!("{}h {}m", seconds / 3600, (seconds / 60) % 60),
    }
}

fn sidebar_rounded_corner_radius(rect: RectF, radius: f32) -> f32 {
    if !radius.is_finite() || !rect.size.width.is_finite() || !rect.size.height.is_finite() {
        return 0.0;
    }
    radius
        .min(rect.size.width * 0.5)
        .min(rect.size.height * 0.5)
        .max(0.0)
}

#[cfg(test)]
mod tests;
