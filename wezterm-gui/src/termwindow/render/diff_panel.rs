//! The Changes panel's window glue: per-window state, where it sits, how it
//! is dragged, and how it is painted.
//!
//! The geometry itself is the pure [`crate::diff_panel::geometry`]; this file
//! only gathers its inputs from the window and acts on its answer.

use crate::diff_panel::exec::{Env, Runner};
use crate::diff_panel::geometry::{
    panel_geometry, PanelArea, PanelGeometry, PanelRequest, PanelSnap,
};
use crate::diff_panel::view::{self, Row};
use crate::diff_panel::wrap::{self, PaneRect, WrapLayout, WrapZone};
use crate::diff_panel::{self, ChangeSource, FileStatus, Limits, LineKind, Scan};
use crate::quad::TripleLayerQuadAllocator;
use crate::termwindow::render::sidebar::{
    contrast_label_color, herd_scan_is_due, lerp_rgba, sidebar_text_cols,
    sidebar_width_scale_for_dpi, truncate_to_cols, FLOAT_GAP, PAD_X, RADIUS,
};
use crate::termwindow::render::RenderScreenLineParams;
use crate::termwindow::{
    tgz_ui_state, DiffPanelAction, DiffPanelEdge, PositionedPane, TermWindowNotif, UIItem,
    UIItemType,
};
use ::window::{CursorIcon, MouseEvent, MouseEventKind as WMEK, MousePress, RectF, WindowOps};
use config::{DiffPanelLongLines, DiffPanelPosition, DiffPanelRaisedMode, SidebarPosition};
use mux::pane::{CachePolicy, Pane, PaneId};
use mux::renderable::RenderableDimensions;
use mux::tab::TabId;
use mux::Mux;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use termwiz::cell::{CellAttributes, Intensity};
use termwiz::color::ColorAttribute;
use termwiz::surface::{Line, SEQ_ZERO};
use wezterm_term::{KeyModifiers, StableRowIndex};
use window::color::LinearRgba;

/// Narrowest and shortest the panel may be dragged, in pixels at 2x.
const MIN_WIDTH_PX: f32 = 360.;
const MIN_HEIGHT_PX: f32 = 240.;
/// Share of the available height a never-dragged panel takes.
const DEFAULT_HEIGHT_SHARE: f32 = 0.62;
/// Thickness of the draggable edges, in pixels at 1x.
const GRIP: f32 = 8.;

/// A scan still running after this long is presumed lost, so it cannot hold
/// up every later one.
const SCAN_WATCHDOG: Duration = Duration::from_secs(60);
/// A scan may use at most this share of the time between scans: a tree that
/// takes a second to diff is re-read every few seconds, not every two.
const SCAN_DUTY_DIVISOR: u32 = 4;
/// How long after a watched change the working copy is re-read: writes come
/// in bursts (a save, a build, a checkout), and one read should see them all.
const WATCH_SETTLE: Duration = Duration::from_millis(300);
/// A tree that keeps changing is re-read at most this share of the time.
const WATCH_DUTY_DIVISOR: u32 = 2;
/// Most files given a chip in the index, and most rows the chips may wrap
/// onto; the rest are counted in a "+N more" marker.
const MAX_CHIPS: usize = 40;
const MAX_CHIPS_EXPANDED: usize = 400;
const MAX_CHIP_ROWS: usize = 3;
const REMOTE_PANE: &str = "Changes are not available for remote panes yet";
/// Characters one notch of a sideways wheel moves the diff.
const H_SCROLL_STEP: usize = 8;

/// The largest scroll offset for `rows` rows outside a paint. `max_scroll`
/// is the last paint's measure, which counts wrapped screen rows; it can be
/// stale when the rows just changed, so it is bounded by the list, and the
/// next paint clamps exactly.
fn scroll_limit(rows: usize, visible: usize, max_scroll: usize) -> usize {
    rows.saturating_sub(visible)
        .max(max_scroll)
        .min(rows.saturating_sub(1))
}

/// What the panel shows for one tab.
#[derive(Default)]
pub struct PaneView {
    scan: Option<Scan>,
    /// The tab has an agent session whose changes can be read, so Session
    /// mode is offered.
    session_linked: bool,
    /// Session or All, as last chosen for this tab. Session falls back to
    /// All while no session is linked.
    mode: config::DiffPanelMode,
    /// The mode the scan on show was made in.
    scanned_mode: Option<config::DiffPanelMode>,
    /// When the scan on show was started.
    scanned_at: Option<Instant>,
    /// How long that scan took.
    scan_cost: Duration,
    /// Paths of files folded down to their header row.
    collapsed: HashSet<String>,
    /// Whether the file index shows every chip rather than its first rows.
    chips_expanded: bool,
    scroll: usize,
    /// Characters the diff is scrolled sideways (`long_lines = "Scroll"`).
    h_scroll: usize,
    rows: Vec<Row>,
    digits: usize,
    /// A file to scroll to once a scan shows it: asked for from outside
    /// (the Worktree panel) while the scan was still running.
    focus: Option<PathBuf>,
}

impl PaneView {
    /// What the next scan should read.
    fn effective_mode(&self) -> config::DiffPanelMode {
        if self.session_linked {
            self.mode
        } else {
            config::DiffPanelMode::All
        }
    }

    fn rebuild(&mut self) {
        match &self.scan {
            Some(Scan::Changes(set)) => {
                self.rows = view::flatten(set, &self.collapsed);
                self.digits = view::line_number_digits(set);
            }
            _ => {
                self.rows.clear();
                self.digits = 1;
            }
        }
    }
}

/// One visible row, copied out of the view so painting can borrow the window.
enum PaintRow {
    File {
        index: usize,
        status: FileStatus,
        path: String,
        added: usize,
        removed: usize,
        collapsed: bool,
        /// The agents that touched it, when the tab has more than one.
        agents: String,
    },
    Gap,
    Line {
        kind: LineKind,
        old_no: Option<u32>,
        new_no: Option<u32>,
        text: String,
        /// A later piece of a line wrapped onto several rows: no numbers
        /// and no marker, only the text, under the first piece's text.
        continued: bool,
    },
    Note(String),
}

/// The agent session running in a pane, as the scan thread needs it to
/// find the session's transcript. Captured on the GUI thread from the herd;
/// the transcript lookup itself touches the filesystem, so it waits for the
/// scan thread.
pub(crate) struct PaneSession {
    /// How the session is named beside its files.
    label: String,
    provider: String,
    session_id: String,
    cwd: Option<PathBuf>,
    /// The home the session's files were found under; `None` for this
    /// machine's.
    home: Option<PathBuf>,
    /// The WSL distro the session runs in: its paths are that distro's.
    distro: Option<String>,
    /// The project the session works in, in the session's own view.
    project_view: Option<String>,
}

/// Resolved transcript paths, by session. Finding a Codex rollout walks
/// its date-sharded store (and, for WSL, does so over the distro share), so
/// it is done once per session rather than on every scan.
static TRANSCRIPT_PATHS: std::sync::LazyLock<
    std::sync::Mutex<HashMap<(String, String, Option<PathBuf>), PathBuf>>,
> = std::sync::LazyLock::new(Default::default);

/// Sessions whose transcript path is remembered before the map is emptied.
const TRANSCRIPT_PATHS_CAP: usize = 64;

impl PaneSession {
    /// The session's transcript file, remembered once found; a remembered
    /// path that has gone is looked up again.
    fn transcript(&self) -> Option<PathBuf> {
        let key = (
            self.provider.clone(),
            self.session_id.clone(),
            self.home.clone(),
        );
        let cached = TRANSCRIPT_PATHS
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(&key)
            .cloned();
        if let Some(path) = cached.filter(|path| path.is_file()) {
            return Some(path);
        }
        let source = crate::agent_herd::transcript_source_for(
            &self.provider,
            Some(&self.session_id),
            self.cwd.as_deref(),
            self.home.as_deref(),
        );
        let crate::agent_herd::TranscriptSource::File(path) = source else {
            return None;
        };
        let mut paths = TRANSCRIPT_PATHS
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if paths.len() >= TRANSCRIPT_PATHS_CAP {
            paths.clear();
        }
        paths.insert(key, path.clone());
        Some(path)
    }

    /// Where the session's touched files are read from. OpenCode keeps no
    /// transcript file: its database is the record.
    fn touch_source(&self) -> Option<crate::agent_herd::touched::TouchSource> {
        if self.provider == "opencode" {
            return Some(crate::agent_herd::touched::TouchSource::OpenCode {
                session_id: self.session_id.clone(),
                home: self.home.clone(),
            });
        }
        self.transcript()
            .map(crate::agent_herd::touched::TouchSource::Transcript)
    }

    /// Mark the files of `set` this session touched. `false` when its
    /// transcript cannot be read, so the filter is not offered.
    fn mark(&self, set: &mut diff_panel::ChangeSet) -> bool {
        let Some(source) = self.touch_source() else {
            return false;
        };
        let label = self.label.clone();
        let touched = match crate::agent_herd::touched::touched_by_source(&source) {
            Ok(touched) => touched,
            Err(err) => {
                log::debug!("diff panel: cannot read {source:?}: {err}");
                return false;
            }
        };
        let root = set.root.to_string_lossy().into_owned();
        // The session wrote its paths in its own view of the files.
        let root_view = self
            .distro
            .as_deref()
            .and_then(|distro| crate::termwindow::wsl_paths::windows_to_wsl(&root, distro))
            .unwrap_or(root);
        diff_panel::mark_session(set, &root_view, &touched, &label);
        true
    }

    /// Add the files under `root` this session touched to `marks`, for the
    /// Worktree panel. Quietly nothing when its record cannot be read.
    pub(crate) fn mark_tree(
        &self,
        root: &std::path::Path,
        marks: &mut crate::file_tree::status::AgentMarks,
    ) {
        let Some(source) = self.touch_source() else {
            return;
        };
        let touched = match crate::agent_herd::touched::touched_by_source(&source) {
            Ok(touched) => touched,
            Err(err) => {
                log::debug!("file tree: cannot read {source:?}: {err}");
                return;
            }
        };
        let root = root.to_string_lossy().into_owned();
        let root_view = self
            .distro
            .as_deref()
            .and_then(|distro| crate::termwindow::wsl_paths::windows_to_wsl(&root, distro))
            .unwrap_or(root);
        marks.add(&root_view, &touched);
    }

    /// The session as the session scan reads it; `None` when its transcript
    /// or its project is not known.
    fn source(&self) -> Option<diff_panel::session::SessionSource> {
        let transcript = self.touch_source()?;
        let project_view = self.project_view.clone()?;
        let to_host: diff_panel::session::ToHost = match self.distro.clone() {
            Some(distro) => Box::new(move |path: &str| {
                crate::termwindow::wsl_paths::wsl_to_windows(path, &distro)
            }),
            None => Box::new(|path: &str| Some(PathBuf::from(path))),
        };
        Some(diff_panel::session::SessionSource {
            label: self.label.clone(),
            session_id: self.session_id.clone(),
            transcript,
            claude: self.provider == "claude",
            project_view,
            to_host,
        })
    }
}

fn snapshot_base() -> PathBuf {
    config::DATA_DIR.join("diff-snapshots")
}

/// Where a pane's changes are to be looked for. Decided on the GUI thread
/// from what the pane says about itself, and settled into a directory and a
/// [`Runner`] on the scan thread, which may have to ask a WSL distro.
pub(crate) enum ScanTarget {
    /// A directory this process can open.
    Dir(PathBuf),
    /// A pane whose program runs inside a WSL distro, where only the distro
    /// knows the directory it is in.
    WslPane {
        /// `(distro, user)` to ask, likeliest first. One for a pane of a WSL
        /// domain; every running distro for a `wsl.exe` typed into an
        /// ordinary pane, which does not say where it went.
        distros: Vec<(String, Option<String>)>,
        pane_id: PaneId,
        /// The directory the shell reported through OSC 7, as a Linux path.
        reported: Option<String>,
        /// The directory to settle for when the distro has no answer.
        fallback: Option<PathBuf>,
    },
}

/// The directory to scan and the environments its client may live in, the
/// likeliest first.
///
/// The client follows the files, not the pane: a working copy on a Windows
/// drive is read by the Windows client even from a WSL pane, and one inside a
/// distro by that distro's. The other side is the fallback for a client that
/// is installed on one side only. `other_distro` is the default WSL distro,
/// which stands in when the pane itself is not in one.
pub(crate) fn settle_scan_target(
    target: ScanTarget,
    other_distro: Option<String>,
) -> Result<(PathBuf, Runner), String> {
    use crate::termwindow::wsl_paths;
    // The pane's own distro, when it is in one.
    let mut pane_env = None;
    let dir = match target {
        ScanTarget::Dir(dir) => dir,
        ScanTarget::WslPane {
            distros,
            pane_id,
            reported,
            fallback,
        } => {
            let found = distros.iter().find_map(|(distro, user)| {
                let linux = wsl_paths::pane_cwd_in_distro(distro, user.as_deref(), pane_id)?;
                Some((distro, user, linux))
            });
            // A reported directory is only as good as the guess at the distro
            // it is in, so it counts when there is a single candidate.
            let found = found.or_else(|| match (distros.as_slice(), reported) {
                ([(distro, user)], Some(linux)) => Some((distro, user, linux)),
                _ => None,
            });
            let settled = found.and_then(|(distro, user, linux)| {
                let dir = wsl_paths::wsl_to_windows(&linux, distro)?;
                Some((dir, distro.clone(), user.clone()))
            });
            match (settled, fallback) {
                (Some((dir, distro, user)), _) => {
                    pane_env = Some((distro, user));
                    dir
                }
                (None, Some(dir)) => dir,
                (None, None) => {
                    return Err("WSL did not say which directory this pane is in".to_string())
                }
            }
        }
    };
    let envs = match wsl_paths::distro_of_unc(&dir.to_string_lossy()) {
        // Inside a distro's own filesystem, whoever is looking at it.
        Some(distro) => {
            let user = pane_env
                .filter(|(pane_distro, _)| pane_distro.eq_ignore_ascii_case(&distro))
                .and_then(|(_, user)| user);
            vec![Env::Wsl { distro, user }, Env::Host]
        }
        None => std::iter::once(Env::Host)
            .chain(
                pane_env
                    .or(other_distro.map(|distro| (distro, None)))
                    .map(|(distro, user)| Env::Wsl { distro, user }),
            )
            .collect(),
    };
    Ok((dir, Runner::new(envs)))
}

/// True when a Windows process image is one of the shims a WSL session runs
/// behind; the Linux program itself is invisible from this side.
fn is_wsl_shim(executable: &str) -> bool {
    let name = executable
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(executable)
        .to_ascii_lowercase();
    matches!(
        name.trim_end_matches(".exe"),
        "wsl" | "wslhost" | "wslrelay"
    )
}

/// How tall the user wants the panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelHeight {
    /// Never dragged: [`DEFAULT_HEIGHT_SHARE`] of the available height.
    Default,
    /// Snapped to the bottom.
    Bottom,
    /// Dragged to this many physical pixels.
    Px(usize),
}

pub struct DiffPanelState {
    /// Tabs the panel is switched on for. One panel per tab: split panes
    /// share it, and its Session mode covers every agent in the tab.
    pub enabled_tabs: HashSet<TabId>,
    /// Dragged width in physical pixels; `None` uses `diff_panel.width_px`.
    pub width: Option<usize>,
    pub height: PanelHeight,
    /// The reservation the last layout pass used. Painting compares it with
    /// the current one to notice a change layout has not caught up with: the
    /// panel is per pane, so switching tabs changes it without any resize.
    layout_width: Cell<usize>,
    relayout_queued: Cell<bool>,
    views: HashMap<TabId, PaneView>,
    scan_started_at: Cell<Option<Instant>>,
    /// Watches the working copy on show, so a written file is re-read at
    /// once instead of at the next poll. `None` where watching is not
    /// possible; the poll still runs either way.
    watch: Option<diff_panel::watch::Watch>,
    /// Body rows that fit, as of the last paint; the wheel scrolls within it.
    visible_rows: Cell<usize>,
    /// Largest scroll offset, as of the last paint. Rows wrapped onto
    /// several screen rows make it larger than `rows - visible_rows`.
    max_scroll: Cell<usize>,
    /// Largest sideways scroll, as of the last paint: how far the widest
    /// visible line runs past the panel.
    h_max: Cell<usize>,
    /// How each pane's rows flowed around the panel in the last paint, so a
    /// click and the IME cursor land where the text was drawn. Only panes
    /// that were wrapped have an entry.
    wraps: RefCell<HashMap<PaneId, WrapLayout>>,
    /// Top of the active pane's input in window pixels, less the gap, as of
    /// this paint (`diff_panel.avoid_input`); a raised panel ends above it.
    input_ceiling: Cell<Option<f32>>,
}

impl DiffPanelState {
    pub fn load() -> Self {
        let (width, height) = tgz_ui_state::load_diff_panel_size();
        Self {
            enabled_tabs: HashSet::new(),
            width,
            height: match height {
                None => PanelHeight::Default,
                Some(0) => PanelHeight::Bottom,
                Some(px) => PanelHeight::Px(px),
            },
            layout_width: Cell::new(0),
            relayout_queued: Cell::new(false),
            views: HashMap::new(),
            scan_started_at: Cell::new(None),
            watch: None,
            visible_rows: Cell::new(0),
            max_scroll: Cell::new(0),
            h_max: Cell::new(0),
            wraps: RefCell::new(HashMap::new()),
            input_ceiling: Cell::new(None),
        }
    }

    fn save(&self) {
        tgz_ui_state::save_diff_panel_size(
            self.width,
            match self.height {
                PanelHeight::Default => None,
                PanelHeight::Bottom => Some(0),
                PanelHeight::Px(px) => Some(px),
            },
        );
    }
}

pub(crate) fn opaque(color: LinearRgba) -> LinearRgba {
    LinearRgba(color.0, color.1, color.2, 1.0)
}

fn resize_cursor(edge: DiffPanelEdge, position: DiffPanelPosition) -> CursorIcon {
    match (edge, position) {
        (DiffPanelEdge::Width, _) => CursorIcon::EwResize,
        (DiffPanelEdge::Height, _) => CursorIcon::NsResize,
        (DiffPanelEdge::Corner, DiffPanelPosition::Right) => CursorIcon::NeswResize,
        (DiffPanelEdge::Corner, DiffPanelPosition::Left) => CursorIcon::NwseResize,
    }
}

impl crate::TermWindow {
    /// The tab on show in this window.
    fn diff_panel_active_tab(&self) -> Option<TabId> {
        Mux::get()
            .get_active_tab_for_window(self.mux_window_id)
            .map(|tab| tab.tab_id())
    }

    /// Whether the panel is switched on for the tab being shown.
    pub fn diff_panel_shown(&self) -> bool {
        if !self.config.diff_panel.enabled || self.diff_panel.enabled_tabs.is_empty() {
            return false;
        }
        self.diff_panel_active_tab()
            .is_some_and(|tab_id| self.diff_panel.enabled_tabs.contains(&tab_id))
    }

    fn diff_panel_scale(&self) -> f32 {
        sidebar_width_scale_for_dpi(self.dimensions.dpi as f64)
    }

    /// The window region the terminal and the Changes panel share: what the
    /// sidebar and the Worktree panel leave.
    fn diff_panel_area(&self) -> PanelArea {
        let mut area = self.side_panel_area();
        area.left += self.file_tree_reserved_width() as f32;
        area
    }

    /// The window region beside the sidebar and the tab bar, where the
    /// terminal and the docked panels sit.
    pub(crate) fn side_panel_area(&self) -> PanelArea {
        let border = self.get_os_border();
        let tab_bar_height = if self.show_tab_bar && !self.sidebar_is_active() {
            self.tab_bar_pixel_height().unwrap_or(0.)
        } else {
            0.
        };
        let (top_bar, bottom_bar) = if self.config.tab_bar_at_bottom {
            (0., tab_bar_height)
        } else {
            (tab_bar_height, 0.)
        };
        let sidebar = self.sidebar_reserved_width() as f32;
        let (sidebar_left, sidebar_right) = match self.config.sidebar_position {
            SidebarPosition::Left => (sidebar, 0.),
            SidebarPosition::Right => (0., sidebar),
        };
        PanelArea {
            left: border.left.get() as f32 + sidebar_left,
            right: self.dimensions.pixel_width as f32 - border.right.get() as f32 - sidebar_right,
            top: border.top.get() as f32 + top_bar,
            bottom: self.dimensions.pixel_height as f32 - border.bottom.get() as f32 - bottom_bar,
            strip_height: self.docked_input_pixel_height(),
        }
    }

    /// Where the panel is right now, or `None` when it is hidden or the
    /// window is too small for it.
    pub fn diff_panel_geometry(&self) -> Option<PanelGeometry> {
        if !self.diff_panel_shown() {
            return None;
        }
        let area = self.diff_panel_area();
        let scale = self.diff_panel_scale();
        let config = &self.config.diff_panel;
        let height = match self.diff_panel.height {
            PanelHeight::Default => Some((area.bottom - area.top) * DEFAULT_HEIGHT_SHARE),
            PanelHeight::Bottom => None,
            PanelHeight::Px(px) => Some(px as f32),
        };
        let request = PanelRequest {
            position: config.position,
            raised_mode: config.raised_mode,
            width: self
                .diff_panel
                .width
                .map(|w| w as f32)
                .unwrap_or(config.width_px as f32 * scale),
            height,
            snap: config.snap_px as f32 * scale,
            min_width: MIN_WIDTH_PX * scale,
            min_height: MIN_HEIGHT_PX * scale,
            max_bottom: if config.avoid_input {
                self.diff_panel.input_ceiling.get()
            } else {
                None
            },
        };
        // Deliberately the same for a pane on the alternate screen. Agents
        // run full-screen there (Claude Code does), and taking the columns
        // for it narrowed the pane for its whole height, so nothing below a
        // raised panel ever got the width back. A wrapped full-screen row is
        // split like any other; clicks are mapped back through the layout.
        panel_geometry(area, request)
    }

    /// Finds where the active pane's input starts, for
    /// `diff_panel.avoid_input`. Runs once per paint, before the panes are
    /// painted, so their wrap zones, the panel and hit-testing until the next
    /// paint all use the same cap.
    pub fn diff_panel_update_input_ceiling(&self, panes: &[PositionedPane]) {
        self.diff_panel.input_ceiling.set(None);
        if self.config.diff_panel.avoid_input {
            let ceiling = self.diff_panel_input_ceiling(panes);
            self.diff_panel.input_ceiling.set(ceiling);
        }
    }

    /// Window pixel row a raised panel must end above to keep
    /// [`wrap::GAP_ROWS`] clear above the active pane's input, or `None`
    /// when the panel is not raised over that pane or its cursor is out of
    /// view. Reads at most [`wrap::INPUT_SEARCH_ROWS`] lines, no I/O.
    fn diff_panel_input_ceiling(&self, panes: &[PositionedPane]) -> Option<f32> {
        // Uncapped: the caller cleared the previous ceiling.
        let geometry = self.diff_panel_geometry()?;
        if geometry.snap != PanelSnap::Raised {
            return None;
        }
        let pos = panes.iter().find(|pos| pos.is_active)?;
        let cell_width = self.render_metrics.cell_size.width as f32;
        let cell_height = self.render_metrics.cell_size.height as f32;
        let (padding_left, _) = self.padding_left_top();
        let left =
            padding_left + self.get_os_border().left.get() as f32 + pos.left as f32 * cell_width;
        let right = left + pos.width as f32 * cell_width;
        if right <= geometry.x || left >= geometry.right() {
            return None;
        }
        let (_, grid_top) = self.pane_grid_top().ok()?;
        let pane_top = grid_top + pos.top as f32 * cell_height;

        let dims = pos.pane.get_dimensions();
        let viewport_top = self
            .get_viewport(pos.pane.pane_id())
            .unwrap_or(dims.physical_top);
        let cursor_row = pos.pane.get_cursor_position().y - viewport_top;
        if cursor_row < 0 || cursor_row >= dims.viewport_rows as StableRowIndex {
            return None;
        }
        let cursor_row = cursor_row as usize;
        let first = cursor_row.saturating_sub(wrap::INPUT_SEARCH_ROWS);
        let (_, lines) = pos.pane.get_lines(
            viewport_top + first as StableRowIndex..viewport_top + cursor_row as StableRowIndex + 1,
        );
        let rules: Vec<bool> = lines
            .iter()
            .map(|line| wrap::is_rule(line.visible_cells().map(|cell| wrap::rule_cell(cell.str()))))
            .collect();
        let top = first + wrap::input_top(&rules, cursor_row - first);
        Some(pane_top + (top as f32 - wrap::GAP_ROWS as f32) * cell_height)
    }

    /// The zone of `pane` the panel's text flows around, when the panel is
    /// raised in `Wrap` mode and reaches the pane.
    pub fn diff_panel_wrap_zone(&self, pane: PaneRect) -> Option<WrapZone> {
        if self.config.diff_panel.raised_mode != DiffPanelRaisedMode::Wrap {
            return None;
        }
        let geometry = self.diff_panel_geometry()?;
        if !geometry.floats() {
            return None;
        }
        wrap::wrap_zone(pane, &geometry, self.config.diff_panel.position)
    }

    /// Records how `pane_id`'s rows were laid out, or that they were not.
    pub fn diff_panel_set_wrap(&self, pane_id: PaneId, layout: Option<WrapLayout>) {
        let mut wraps = self.diff_panel.wraps.borrow_mut();
        match layout {
            Some(layout) => {
                wraps.insert(pane_id, layout);
            }
            None => {
                wraps.remove(&pane_id);
            }
        }
    }

    /// Forgets the layouts of panes that are no longer painted.
    pub fn diff_panel_retain_wraps(&self, live: &HashSet<PaneId>) {
        self.diff_panel
            .wraps
            .borrow_mut()
            .retain(|pane_id, _| live.contains(pane_id));
    }

    /// The viewport cell under a pane-local screen cell, if the pane's text
    /// was wrapped around the panel.
    pub fn diff_panel_wrap_hit(
        &self,
        pane_id: PaneId,
        row: i64,
        column: usize,
    ) -> Option<(i64, usize)> {
        let wraps = self.diff_panel.wraps.borrow();
        let (row, column) = wraps.get(&pane_id)?.hit(row as isize, column);
        Some((row as i64, column))
    }

    /// The pane-local screen cell a viewport cell was drawn at, if the
    /// pane's text was wrapped around the panel. `Some(None)` when it
    /// scrolled out of view.
    pub fn diff_panel_wrap_locate(
        &self,
        pane_id: PaneId,
        row: usize,
        column: usize,
    ) -> Option<Option<(usize, usize)>> {
        let wraps = self.diff_panel.wraps.borrow();
        Some(wraps.get(&pane_id)?.locate(row, column))
    }

    /// Pixels of width the terminal gives up for the panel.
    ///
    /// Frozen at its starting value while an edge is being dragged, so the
    /// pane reflows once on release instead of on every pixel of the drag.
    pub fn diff_panel_reserved_width(&self) -> usize {
        if let Some((item, _)) = self.dragging.as_ref() {
            if let UIItemType::DiffPanelResize { start_reserved, .. } = item.item_type {
                return start_reserved;
            }
        }
        self.diff_panel_geometry()
            .map(|g| g.reserved_width as usize)
            .unwrap_or(0)
    }

    /// [`Self::diff_panel_reserved_width`] for the layout pass, which also
    /// records what it used.
    pub fn diff_panel_layout_width(&self) -> usize {
        let width = self.diff_panel_reserved_width();
        self.diff_panel.layout_width.set(width);
        width
    }

    pub fn diff_panel_left_reserved(&self) -> usize {
        match self.config.diff_panel.position {
            DiffPanelPosition::Left => self.diff_panel_reserved_width(),
            DiffPanelPosition::Right => 0,
        }
    }

    pub fn diff_panel_right_reserved(&self) -> usize {
        match self.config.diff_panel.position {
            DiffPanelPosition::Left => 0,
            DiffPanelPosition::Right => self.diff_panel_reserved_width(),
        }
    }

    /// `(shift_left, extra_width)` for the docked input strip: a panel that
    /// stops above the strip hands the width it took from the terminal to it.
    pub fn diff_panel_strip_extra(&self) -> (f32, f32) {
        let extra = self
            .diff_panel_geometry()
            .map(|g| g.strip_extra_width)
            .unwrap_or(0.);
        match self.config.diff_panel.position {
            DiffPanelPosition::Left => (extra, extra),
            DiffPanelPosition::Right => (0., extra),
        }
    }

    /// The part of a pane's width, starting at `pane_x`, that a floating
    /// panel docked on the right leaves uncovered.
    pub fn diff_panel_clear_width(&self, pane_x: f32, pane_w: f32) -> f32 {
        match self.diff_panel_geometry() {
            Some(g)
                if g.floats()
                    && self.config.diff_panel.position == DiffPanelPosition::Right
                    && pane_x + pane_w > g.x =>
            {
                (g.x - pane_x).max(0.)
            }
            _ => pane_w,
        }
    }

    pub(crate) fn relayout_for_diff_panel(&mut self) {
        if let Some(window) = self.window.as_ref().map(|w| w.clone()) {
            let dims = self.dimensions;
            self.apply_dimensions(&dims, None, &window);
            window.invalidate();
        }
    }

    /// Show or hide the panel for the tab `pane_id` is in.
    pub fn toggle_diff_panel_pane(&mut self, pane_id: PaneId) {
        if !self.config.diff_panel.enabled {
            return;
        }
        // An overlay pane belongs to no tab of its own: it stands in for the
        // tab on show.
        let tab_id = Mux::get()
            .resolve_pane_id(pane_id)
            .map(|(_, _, tab_id)| tab_id)
            .or_else(|| self.diff_panel_active_tab());
        let Some(tab_id) = tab_id else {
            return;
        };
        // Tabs closed while their panel was open.
        let mux = Mux::get();
        self.diff_panel
            .enabled_tabs
            .retain(|tab| mux.get_tab(*tab).is_some());
        self.diff_panel
            .views
            .retain(|tab, _| mux.get_tab(*tab).is_some());
        if self.diff_panel.enabled_tabs.remove(&tab_id) {
            self.diff_panel.views.remove(&tab_id);
            if self.diff_panel.enabled_tabs.is_empty() {
                // Nothing on show to keep current.
                self.diff_panel.watch = None;
            }
        } else {
            self.diff_panel.enabled_tabs.insert(tab_id);
            self.diff_panel.views.insert(
                tab_id,
                PaneView {
                    mode: self.config.diff_panel.default_mode,
                    ..PaneView::default()
                },
            );
            // Housekeeping rides on the first use rather than on startup.
            static PRUNED: std::sync::Once = std::sync::Once::new();
            PRUNED.call_once(|| {
                std::thread::spawn(|| {
                    diff_panel::snapshot::prune(&snapshot_base(), std::time::SystemTime::now())
                });
            });
        }
        self.relayout_for_diff_panel();
    }

    /// Where the changes `pane` should show are to be looked for.
    pub(crate) fn diff_panel_target(&self, pane: &Arc<dyn Pane>) -> Result<ScanTarget, String> {
        let domain = Mux::get()
            .get_domain(pane.domain_id())
            .filter(|domain| domain.downcast_ref::<mux::domain::LocalDomain>().is_some())
            .ok_or_else(|| REMOTE_PANE.to_string())?;
        let cwd = pane
            .get_current_working_dir(CachePolicy::AllowStale)
            .map(|url| url.to_file_path());

        if cfg!(windows) {
            use crate::termwindow::wsl_paths;
            let domain_name = domain.domain_name();
            // What OSC 7 from inside a distro resolves to: a UNC naming this
            // machine. Anything else is `wsl.exe`'s own directory, which says
            // nothing about where the shell inside it is.
            let reported = cwd
                .as_ref()
                .and_then(|cwd| cwd.as_ref().ok())
                .and_then(|cwd| wsl_paths::unc_host_path_to_linux(&cwd.to_string_lossy()));
            if let Some(distro) = wsl_paths::distro_for_domain(domain_name, &self.config) {
                let user = wsl_paths::wsl_domains(&self.config)
                    .into_iter()
                    .find(|wsl| wsl.name == domain_name)
                    .and_then(|wsl| wsl.username);
                return Ok(ScanTarget::WslPane {
                    distros: vec![(distro, user)],
                    pane_id: pane.pane_id(),
                    reported,
                    fallback: None,
                });
            }
            // `wsl.exe` run by hand in an ordinary pane. Which distro it
            // entered is not visible from here, so each running one is asked;
            // a distro the pane is not in simply has no such pane.
            let shim = pane
                .get_foreground_process_name(CachePolicy::AllowStale)
                .is_some_and(|name| is_wsl_shim(&name));
            let distros = if shim {
                Self::running_wsl_distros()
            } else {
                vec![]
            };
            if !distros.is_empty() {
                return Ok(ScanTarget::WslPane {
                    distros: distros.into_iter().map(|distro| (distro, None)).collect(),
                    pane_id: pane.pane_id(),
                    reported,
                    fallback: cwd.and_then(|cwd| cwd.ok()),
                });
            }
        }

        // A shell on another host reports a `file://host/...` this machine
        // cannot open.
        cwd.ok_or_else(|| "This pane has not reported its directory".to_string())?
            .map(ScanTarget::Dir)
            .map_err(|_| REMOTE_PANE.to_string())
    }

    /// Running distros, the default first; just the default while it is not
    /// yet known which are running. Asking a stopped one would boot it.
    fn running_wsl_distros() -> Vec<String> {
        if !cfg!(windows) {
            return vec![];
        }
        let distros = crate::termwindow::wsl_paths::cached_distros();
        let running: Vec<String> = distros
            .iter()
            .filter(|distro| distro.state == config::WSL_STATE_RUNNING)
            .map(|distro| distro.name.clone())
            .collect();
        if running.is_empty() && distros.iter().all(|distro| distro.state.is_empty()) {
            return Self::default_wsl_distro().into_iter().collect();
        }
        running
    }

    pub(crate) fn default_wsl_distro() -> Option<String> {
        if !cfg!(windows) {
            return None;
        }
        crate::termwindow::wsl_paths::cached_distros()
            .iter()
            .find(|distro| distro.is_default)
            .map(|distro| distro.name.clone())
    }

    /// The agent sessions bound to the panes of `tab_id`, for vendors whose
    /// transcript records the files they touch, in pane order. `None` while
    /// the herd is being updated: not known, which is not the same as none.
    pub(crate) fn diff_panel_sessions(&self, tab_id: TabId) -> Option<Vec<PaneSession>> {
        let Some(tab) = Mux::get().get_tab(tab_id) else {
            return Some(vec![]);
        };
        let panes: Vec<PaneId> = tab
            .iter_panes_ignoring_zoom()
            .iter()
            .map(|pos| pos.pane.pane_id())
            .collect();
        // `try_`: this runs from paint, and a herd update holding the state
        // must cost one skipped refresh, never a panic.
        let herd = self.agent_herd_state.try_borrow().ok()?;
        let mut sessions: Vec<(usize, PaneSession)> = herd
            .agents
            .iter()
            .filter(|agent| matches!(agent.provider.as_str(), "claude" | "codex" | "opencode"))
            .filter_map(|agent| {
                let order = panes.iter().position(|pane| Some(*pane) == agent.pane_id)?;
                let distro = agent.origin.distro().map(str::to_string);
                // The session's own view of its project: a Linux path for
                // one inside a distro.
                let project_view = agent
                    .project_root
                    .as_deref()
                    .or(agent.cwd.as_deref())
                    .map(|path| path.to_string_lossy().into_owned())
                    .map(|path| match distro.as_deref() {
                        Some(distro) if !path.starts_with('/') => {
                            crate::termwindow::wsl_paths::windows_to_wsl(&path, distro)
                                .unwrap_or(path)
                        }
                        _ => path,
                    });
                Some((
                    order,
                    PaneSession {
                        label: truncate_to_cols(&agent.name, 20).to_string(),
                        provider: agent.provider.clone(),
                        session_id: agent.session_id.clone()?,
                        cwd: agent.cwd.clone(),
                        home: agent.home.clone(),
                        distro,
                        project_view,
                    },
                ))
            })
            .collect();
        sessions.sort_by_key(|(order, _)| *order);
        // Two agents of the same name are told apart by their pane's place.
        let labels: Vec<String> = sessions.iter().map(|(_, s)| s.label.clone()).collect();
        for (order, session) in &mut sessions {
            if labels
                .iter()
                .filter(|label| **label == session.label)
                .count()
                > 1
            {
                session.label = format!("{} #{}", session.label, *order + 1);
            }
        }
        Some(sessions.into_iter().map(|(_, session)| session).collect())
    }

    fn diff_panel_publish(
        &mut self,
        tab_id: TabId,
        started: Instant,
        result: Scan,
        mode: config::DiffPanelMode,
    ) {
        if !self.diff_panel.enabled_tabs.contains(&tab_id) {
            return;
        }
        let visible = self.diff_panel.visible_rows.get();
        let max_scroll = self.diff_panel.max_scroll.get();
        let Some(view) = self.diff_panel.views.get_mut(&tab_id) else {
            return;
        };
        view.scanned_at = Some(started);
        view.scan_cost = started.elapsed();
        // The user switched modes while this scan ran; the next one is due.
        if view.effective_mode() != mode {
            view.scanned_at = None;
            return;
        }
        let mode_changed = view.scanned_mode != Some(mode);
        view.scanned_mode = Some(mode);
        if !mode_changed && view.scan.as_ref() == Some(&result) {
            return;
        }
        // Files reorder as they change. Someone reading further down keeps
        // their place: the same file, the same distance below its header.
        let anchor = match (&view.scan, view.scroll) {
            (Some(Scan::Changes(set)), scroll) if scroll > 0 => {
                view::file_at_row(&view.rows, scroll)
                    .and_then(|(file, delta)| Some((set.files.get(file)?.path.clone(), delta)))
            }
            _ => None,
        };
        view.scan = Some(result);
        view.rebuild();
        if let (Some((path, delta)), Some(Scan::Changes(set))) = (anchor, &view.scan) {
            let row = set
                .files
                .iter()
                .position(|file| file.path == path)
                .and_then(|file| view::row_of_file(&view.rows, file));
            if let Some(row) = row {
                view.scroll = row + delta;
            }
        }
        view.scroll = view
            .scroll
            .min(scroll_limit(view.rows.len(), visible, max_scroll));
        // A file asked for gets one scan to show up in.
        if let Some(path) = view.focus.take() {
            self.diff_panel_scroll_to_path(tab_id, &path);
        }
        if let Some(window) = self.window.as_ref() {
            window.invalidate();
        }
    }

    /// Show the panel for the tab `pane_id` is in and scroll it to the file
    /// at `path` (absolute), now or once a scan shows it.
    pub fn diff_panel_focus_path(&mut self, pane_id: PaneId, path: PathBuf) {
        if !self.config.diff_panel.enabled {
            return;
        }
        if !self.diff_panel_shown() {
            self.toggle_diff_panel_pane(pane_id);
        }
        let Some(tab_id) = self.diff_panel_active_tab() else {
            return;
        };
        if !self.diff_panel_scroll_to_path(tab_id, &path) {
            if let Some(view) = self.diff_panel.views.get_mut(&tab_id) {
                view.focus = Some(path);
            }
        }
    }

    /// Scroll to the file at `path`; `false` when the scan on show has none.
    fn diff_panel_scroll_to_path(&mut self, tab_id: TabId, path: &std::path::Path) -> bool {
        let index = match self
            .diff_panel
            .views
            .get(&tab_id)
            .and_then(|view| view.scan.as_ref())
        {
            Some(Scan::Changes(set)) => set.files.iter().position(|file| {
                let mut at = set.root.clone();
                at.extend(file.path.split('/'));
                at == path
            }),
            _ => None,
        };
        match index {
            Some(index) => {
                self.diff_panel_jump_to_file(index);
                true
            }
            None => false,
        }
    }

    /// Start a scan for `pane` when the one on show has gone stale. The scan
    /// itself runs on its own thread: it spawns processes and walks trees.
    fn diff_panel_refresh(&mut self, pane: &Arc<dyn Pane>) {
        let Some(tab_id) = self.diff_panel_active_tab() else {
            return;
        };
        let now = Instant::now();
        // Which sessions the tab has is a herd lookup, not I/O: cheap enough
        // for every paint, and a new agent offers Session mode at once.
        let Some(sessions) = self.diff_panel_sessions(tab_id) else {
            return;
        };
        let Some(view) = self.diff_panel.views.get_mut(&tab_id) else {
            return;
        };
        let linked = !sessions.is_empty();
        if view.session_linked != linked {
            view.session_linked = linked;
            view.scanned_at = None;
        }
        let mode = view.effective_mode();
        let (scanned_at, cost) = (view.scanned_at, view.scan_cost);
        // A change the watch saw is read as soon as the burst it belongs to
        // has had a moment to finish; with nothing seen, the poll decides.
        let changed = self
            .diff_panel
            .watch
            .as_ref()
            .filter(|watch| watch.is_dirty())
            .is_some_and(|watch| {
                let view = self.diff_panel.views.get(&tab_id);
                matches!(
                    view.and_then(|view| view.scan.as_ref()),
                    Some(Scan::Changes(set)) if set.root == watch.root()
                )
            });
        let ttl = if changed {
            WATCH_SETTLE.max(cost * WATCH_DUTY_DIVISOR)
        } else {
            Duration::from_millis(self.config.diff_panel.refresh_ms.max(250))
                .max(cost * SCAN_DUTY_DIVISOR)
        };
        // Come back when the next scan is due even if nothing else repaints.
        self.update_next_frame_time(Some(now + ttl));
        if !herd_scan_is_due(
            self.diff_panel.scan_started_at.get(),
            scanned_at,
            ttl,
            SCAN_WATCHDOG,
            now,
        ) {
            return;
        }
        let target = match self.diff_panel_target(pane) {
            Ok(target) => Ok(target),
            // Session mode reads what the agents name, not the pane's
            // directory, so a pane that has not said where it is still works.
            Err(reason) if mode == config::DiffPanelMode::All => {
                self.diff_panel_publish(tab_id, now, Scan::Unavailable(reason), mode);
                return;
            }
            Err(reason) => Err(reason),
        };
        let Some(window) = self.window.clone() else {
            return;
        };
        let limits = Limits {
            max_file_bytes: self.config.diff_panel.max_file_bytes,
            snapshot_max_files: self.config.diff_panel.snapshot_max_files,
            nested_max_depth: self.config.diff_panel.nested_max_depth,
            nested_max_roots: self.config.diff_panel.nested_max_roots,
        };
        let other_distro = Self::default_wsl_distro();
        let trusted: Vec<PathBuf> = self
            .config
            .diff_panel
            .trusted_repos
            .iter()
            .map(|repo| crate::termwindow::tgz_ssh_setup::expand_home(repo, &config::HOME_DIR))
            .collect();
        let watched = self.diff_panel.watch.as_ref().map(|watch| {
            watch.clear();
            watch.root().to_path_buf()
        });
        self.diff_panel.scan_started_at.set(Some(now));
        let spawned = std::thread::Builder::new()
            .name("diff-panel-scan".into())
            .spawn(move || {
                let settled = target
                    .and_then(|target| settle_scan_target(target, other_distro.clone()))
                    .map(|(dir, runner)| (dir, runner.trusting(trusted.clone())));
                let settled_in = now.elapsed();
                let result = match (mode, settled) {
                    (config::DiffPanelMode::Session, settled) => {
                        // The pane's own client environments when it said
                        // where it is; this machine's (and WSL's) otherwise.
                        let runner = match settled {
                            Ok((_, runner)) => runner,
                            Err(_) => Runner::new(
                                std::iter::once(Env::Host)
                                    .chain(
                                        other_distro.map(|distro| Env::Wsl { distro, user: None }),
                                    )
                                    .collect(),
                            )
                            .trusting(trusted),
                        };
                        let sources: Vec<_> =
                            sessions.iter().filter_map(PaneSession::source).collect();
                        if sources.is_empty() {
                            Scan::Unavailable(
                                "The agents in this tab have no transcript to read yet".into(),
                            )
                        } else {
                            diff_panel::session::scan_session(&sources, &runner, limits)
                        }
                    }
                    (config::DiffPanelMode::All, Ok((dir, runner))) => {
                        let mut result = diff_panel::scan(&dir, &runner, &snapshot_base(), limits);
                        if let Scan::Changes(set) = &mut result {
                            for session in &sessions {
                                session.mark(set);
                            }
                        }
                        // Like the herd scan: a slow one is worth a line, so
                        // "the panel is slow" can be told apart from "the
                        // client is slow" after the fact.
                        if now.elapsed() > Duration::from_secs(2) {
                            log::info!(
                                "diff panel scan of {} took {:?} ({:?} finding the directory)",
                                dir.display(),
                                now.elapsed(),
                                settled_in
                            );
                        }
                        result
                    }
                    (config::DiffPanelMode::All, Err(reason)) => Scan::Unavailable(reason),
                };
                // Follow the working copy on show. Started here because
                // registering a large tree takes a while on some platforms.
                // Session mode follows the transcripts through the poll: its
                // root can be a parent of several projects, too big to watch.
                let watch = match &result {
                    Scan::Changes(set)
                        if mode == config::DiffPanelMode::All
                            && watched.as_deref() != Some(set.root.as_path()) =>
                    {
                        let window = window.clone();
                        diff_panel::watch::Watch::start(&set.root, move || {
                            window.notify(TermWindowNotif::Apply(Box::new(|term_window| {
                                if let Some(window) = term_window.window.as_ref() {
                                    window.invalidate();
                                }
                            })));
                        })
                        .map_err(|err| {
                            log::debug!("diff panel: cannot watch {}: {err:#}", set.root.display())
                        })
                        .ok()
                    }
                    _ => None,
                };
                window.notify(TermWindowNotif::Apply(Box::new(move |term_window| {
                    term_window.diff_panel.scan_started_at.set(None);
                    if watch.is_some() {
                        term_window.diff_panel.watch = watch;
                    }
                    term_window.diff_panel_publish(tab_id, now, result, mode);
                })));
            });
        if let Err(err) = spawned {
            log::warn!("diff panel: could not start a scan thread: {err:#}");
            self.diff_panel.scan_started_at.set(None);
        }
    }

    /// Scroll the panel so file `index`'s diff starts at the top, unfolding
    /// it if it was folded.
    pub fn diff_panel_jump_to_file(&mut self, index: usize) {
        let visible = self.diff_panel.visible_rows.get();
        let max_scroll = self.diff_panel.max_scroll.get();
        let Some(tab_id) = self.diff_panel_active_tab() else {
            return;
        };
        let Some(view) = self.diff_panel.views.get_mut(&tab_id) else {
            return;
        };
        let path = match &view.scan {
            Some(Scan::Changes(set)) => set.files.get(index).map(|file| file.path.clone()),
            _ => None,
        };
        if let Some(path) = path {
            if view.collapsed.remove(&path) {
                view.rebuild();
            }
        }
        if let Some(row) = view::row_of_file(&view.rows, index) {
            view.scroll = row.min(scroll_limit(view.rows.len(), visible, max_scroll));
        }
    }

    /// Clicks and wheel on the panel. `target` is the header button or the
    /// file row under the pointer, if any.
    pub fn mouse_event_diff_panel(
        &mut self,
        target: Option<Result<DiffPanelAction, usize>>,
        pane: Arc<dyn Pane>,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        context.set_cursor(Some(CursorIcon::Default));
        let pane_id = pane.pane_id();
        let Some(tab_id) = self.diff_panel_active_tab() else {
            return;
        };
        // Sideways: a horizontal wheel, or Shift + wheel for a mouse that
        // has none. Only when lines scroll sideways at all.
        let sideways = match event.kind {
            WMEK::HorzScrollCols(amount) => Some(amount),
            WMEK::VertScrollLines(amount) if event.modifiers.contains(KeyModifiers::SHIFT) => {
                Some(amount)
            }
            _ => None,
        };
        if let Some(amount) = sideways {
            if self.config.diff_panel.long_lines == DiffPanelLongLines::Scroll {
                let h_max = self.diff_panel.h_max.get();
                if let Some(view) = self.diff_panel.views.get_mut(&tab_id) {
                    let next = view::stepped(view.h_scroll, amount as isize, h_max, H_SCROLL_STEP);
                    if next != view.h_scroll {
                        view.h_scroll = next;
                        context.invalidate();
                    }
                }
                return;
            }
        }
        if let WMEK::VertScrollLines(amount) = event.kind {
            let visible = self.diff_panel.visible_rows.get();
            let max_scroll = self.diff_panel.max_scroll.get();
            if let Some(view) = self.diff_panel.views.get_mut(&tab_id) {
                let max = scroll_limit(view.rows.len(), visible, max_scroll);
                let next = view::stepped(view.scroll, amount as isize, max, 3);
                if next != view.scroll {
                    view.scroll = next;
                    context.invalidate();
                }
            }
            return;
        }
        if event.kind != WMEK::Release(MousePress::Left) {
            return;
        }
        self.pressed_ui_item = None;
        match target {
            None => {}
            Some(Ok(DiffPanelAction::Close)) => self.toggle_diff_panel_pane(pane_id),
            Some(Ok(DiffPanelAction::ToggleSessionFilter)) => {
                if let Some(view) = self.diff_panel.views.get_mut(&tab_id) {
                    view.mode = match view.mode {
                        config::DiffPanelMode::Session => config::DiffPanelMode::All,
                        config::DiffPanelMode::All => config::DiffPanelMode::Session,
                    };
                    // Show "Reading changes" rather than the other mode's
                    // files until the new scan is in.
                    view.scan = None;
                    view.scanned_at = None;
                    view.scanned_mode = None;
                    view.rebuild();
                    view.scroll = 0;
                }
                context.invalidate();
            }
            Some(Ok(DiffPanelAction::ToggleChips)) => {
                if let Some(view) = self.diff_panel.views.get_mut(&tab_id) {
                    view.chips_expanded = !view.chips_expanded;
                }
                context.invalidate();
            }
            Some(Ok(DiffPanelAction::Refresh)) => {
                if let Some(view) = self.diff_panel.views.get_mut(&tab_id) {
                    view.scanned_at = None;
                    view.scan_cost = Duration::ZERO;
                }
                context.invalidate();
            }
            // Not undoable: every change shown so far stops being a change.
            Some(Ok(DiffPanelAction::ResetBaseline)) => {
                self.file_tree_confirm(
                    "Reset the Changes baseline? The files as they are now become \
                     the starting point, and the changes listed so far are no longer shown."
                        .to_string(),
                    move |term_window| {
                        if let Some(view) = term_window.diff_panel.views.get_mut(&tab_id) {
                            if let Some(Scan::Changes(set)) = &view.scan {
                                if set.source == ChangeSource::Snapshot {
                                    diff_panel::snapshot::reset(&snapshot_base(), &set.root);
                                }
                            }
                            view.scanned_at = None;
                        }
                        if let Some(window) = term_window.window.as_ref() {
                            window.invalidate();
                        }
                    },
                );
                context.invalidate();
            }
            Some(Err(index)) => {
                if let Some(view) = self.diff_panel.views.get_mut(&tab_id) {
                    let path = match &view.scan {
                        Some(Scan::Changes(set)) => set.files.get(index).map(|f| f.path.clone()),
                        _ => None,
                    };
                    if let Some(path) = path {
                        if !view.collapsed.remove(&path) {
                            view.collapsed.insert(path);
                        }
                        view.rebuild();
                        let visible = self.diff_panel.visible_rows.get();
                        let max_scroll = self.diff_panel.max_scroll.get();
                        view.scroll =
                            view.scroll
                                .min(scroll_limit(view.rows.len(), visible, max_scroll));
                    }
                }
                context.invalidate();
            }
        }
    }

    /// Queue a layout pass when the reservation changed without one, e.g.
    /// after switching to a tab whose pane has the panel in another state.
    fn diff_panel_sync_layout(&self) {
        if self.dragging.is_some() || self.diff_panel.relayout_queued.get() {
            return;
        }
        if self.diff_panel_reserved_width() == self.diff_panel.layout_width.get() {
            return;
        }
        let Some(window) = self.window.as_ref() else {
            return;
        };
        self.diff_panel.relayout_queued.set(true);
        window.notify(TermWindowNotif::Apply(Box::new(|term_window| {
            term_window.diff_panel.relayout_queued.set(false);
            term_window.relayout_for_diff_panel();
            // Whatever the pass did, do not ask for another one for the same
            // reservation: a window too small to honour it would loop.
            let width = term_window.diff_panel_reserved_width();
            term_window.diff_panel.layout_width.set(width);
        })));
    }

    pub fn mouse_event_diff_panel_resize(
        &mut self,
        edge: DiffPanelEdge,
        item: UIItem,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        context.set_cursor(Some(resize_cursor(edge, self.config.diff_panel.position)));
        if event.kind == WMEK::Press(MousePress::Left) {
            self.dragging.replace((item, event));
        }
    }

    pub fn drag_diff_panel_resize(
        &mut self,
        edge: DiffPanelEdge,
        item: UIItem,
        start_event: MouseEvent,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        let position = self.config.diff_panel.position;
        context.set_cursor(Some(resize_cursor(edge, position)));
        let area = self.diff_panel_area();
        let scale = self.diff_panel_scale();
        let (x, y) = (event.coords.x as f32, event.coords.y as f32);

        let before = (self.diff_panel.width, self.diff_panel.height);
        if edge != DiffPanelEdge::Height {
            let width = match position {
                DiffPanelPosition::Left => x - area.left,
                DiffPanelPosition::Right => area.right - x,
            };
            self.diff_panel.width = Some(width.max(MIN_WIDTH_PX * scale) as usize);
        }
        if edge != DiffPanelEdge::Width {
            // Kept as dragged even inside a snap zone: the geometry snaps what
            // is drawn, and dragging back out lifts the panel off again.
            let height = (y - area.top).max(MIN_HEIGHT_PX * scale);
            self.diff_panel.height = PanelHeight::Px(height as usize);
        }
        if before != (self.diff_panel.width, self.diff_panel.height) {
            self.quad_generation += 1;
            context.invalidate();
        }
        self.dragging.replace((item, start_event));
    }

    /// The drag is over: settle the size, remember it, and let the terminal
    /// take up whatever the panel now leaves it.
    pub fn finish_diff_panel_resize(&mut self) {
        if let Some(geometry) = self.diff_panel_geometry() {
            self.diff_panel.width = Some(geometry.width as usize);
            self.diff_panel.height = match geometry.snap {
                PanelSnap::Bottom => PanelHeight::Bottom,
                PanelSnap::Strip | PanelSnap::Raised => PanelHeight::Px(geometry.height as usize),
            };
        }
        self.diff_panel.save();
        self.relayout_for_diff_panel();
    }

    pub(crate) fn diff_panel_text(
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
        let cell_width = self.render_metrics.cell_size.width as usize;
        let cell_height = self.render_metrics.cell_size.height as usize;
        let cols = sidebar_text_cols(pixel_width, cell_width);
        if cols == 0 {
            return Ok(());
        }
        let text = truncate_to_cols(text, cols);
        let mut attrs = CellAttributes::default();
        attrs.set_foreground(ColorAttribute::TrueColorWithDefaultFallback(fg.to_srgb()));
        if bold {
            attrs.set_intensity(Intensity::Bold);
        }
        let mut line = Line::from_text(text, &attrs, 1, None);
        line.resize(cols, SEQ_ZERO);

        let palette = self.palette().clone();
        let gl_state = self.render_state.as_ref().unwrap();
        let white_space = gl_state.util_sprites.white_space.texture_coords();
        let filled_box = gl_state.util_sprites.filled_box.texture_coords();
        self.render_screen_line(
            RenderScreenLineParams {
                top_pixel_y: y,
                left_pixel_x: x,
                pixel_width,
                stable_line_idx: None,
                line: &line,
                selection: 0..0,
                cursor: &Default::default(),
                palette: &palette,
                dims: &RenderableDimensions {
                    cols,
                    physical_top: 0,
                    scrollback_rows: 0,
                    scrollback_top: 0,
                    viewport_rows: 1,
                    dpi: self.terminal_size.dpi,
                    pixel_height: cell_height,
                    pixel_width: pixel_width as usize,
                    reverse_video: false,
                },
                config: &self.config,
                cursor_border_color: LinearRgba::default(),
                foreground: fg,
                pane: None,
                is_active: true,
                selection_fg: LinearRgba::default(),
                selection_bg: LinearRgba::default(),
                cursor_fg: LinearRgba::default(),
                cursor_bg: LinearRgba::default(),
                cursor_is_default_color: true,
                white_space,
                filled_box,
                window_is_transparent: true,
                default_bg: bg,
                style: None,
                font: None,
                use_pixel_positioning: self.config.experimental_pixel_positioning,
                render_metrics: self.render_metrics,
                shape_key: None,
                password_input: false,
            },
            layers,
        )
        .map(|_| ())
    }

    pub fn paint_diff_panel(
        &mut self,
        layers: &mut TripleLayerQuadAllocator,
    ) -> anyhow::Result<()> {
        self.diff_panel_sync_layout();
        let Some(geometry) = self.diff_panel_geometry() else {
            return Ok(());
        };
        let position = self.config.diff_panel.position;
        let dpi_scale = (self.dimensions.dpi as f32 / 96.).clamp(1., 2.5);
        let cell_w = self.render_metrics.cell_size.width as f32;
        let cell_h = self.render_metrics.cell_size.height as f32;
        let gap = FLOAT_GAP * dpi_scale;
        let pad_x = PAD_X * dpi_scale;
        let radius = RADIUS * dpi_scale;
        let stroke = dpi_scale.max(1.);
        let grip = GRIP * dpi_scale;
        // The gap between two pieces of a chrome label (a letter and a name,
        // a name and its counts).
        let sp = (6. * dpi_scale).round();

        // The card floats inside the panel's box, clear of the window edge,
        // the terminal beside it and whatever lies below.
        let card: RectF = euclid::rect(
            geometry.x + gap,
            geometry.y + gap,
            (geometry.width - gap * 2.).max(1.),
            (geometry.height - gap * 2.).max(1.),
        );

        let sb = self.sidebar_palette();
        let surface = opaque(sb.surface);
        let border = opaque(lerp_rgba(sb.surface, sb.text_meta, 0.35));
        self.sidebar_rounded_fill(layers, 1, card, radius, border)?;
        self.sidebar_rounded_fill(
            layers,
            1,
            euclid::rect(
                card.origin.x + stroke,
                card.origin.y + stroke,
                (card.size.width - stroke * 2.).max(1.),
                (card.size.height - stroke * 2.).max(1.),
            ),
            (radius - stroke).max(0.),
            surface,
        )?;

        // Registered first, so everything pushed after it wins the hit test.
        self.ui_items.push(UIItem {
            x: geometry.x.max(0.) as usize,
            y: geometry.y.max(0.) as usize,
            width: geometry.width as usize,
            height: geometry.height as usize,
            item_type: UIItemType::DiffPanelBody,
        });

        let Some(pane) = self.get_active_pane_or_overlay() else {
            return Ok(());
        };
        let Some(tab_id) = self.diff_panel_active_tab() else {
            return Ok(());
        };
        self.diff_panel_refresh(&pane);

        let (green, red, amber) = {
            let palette = self.palette();
            (
                palette.colors.0[2].to_linear(),
                palette.colors.0[1].to_linear(),
                palette.colors.0[3].to_linear(),
            )
        };
        let hovered = self
            .last_ui_item
            .as_ref()
            .map(|item| item.item_type.clone());

        // Header: title and source on the left, totals and buttons on the right.
        let header_h = (cell_h + 12. * dpi_scale).ceil();
        let header_y = card.origin.y + stroke;
        let text_y = header_y + (header_h - cell_h) * 0.5;
        let chips_expanded = self
            .diff_panel
            .views
            .get(&tab_id)
            .is_some_and(|view| view.chips_expanded);
        // The file index: one chip per file, most recently written first.
        let chips: Vec<(FileStatus, String, usize, usize, bool)> = match self
            .diff_panel
            .views
            .get(&tab_id)
            .and_then(|view| view.scan.as_ref())
        {
            Some(Scan::Changes(set)) if set.files.len() > 1 => set
                .files
                .iter()
                .take(if chips_expanded {
                    MAX_CHIPS_EXPANDED
                } else {
                    MAX_CHIPS
                })
                .map(|file| {
                    (
                        file.status,
                        view::file_name(&file.path).to_string(),
                        file.added,
                        file.removed,
                        file.fresh,
                    )
                })
                .collect(),
            _ => Vec::new(),
        };
        let (source, totals, is_snapshot, summary) = match self
            .diff_panel
            .views
            .get(&tab_id)
            .and_then(|view| view.scan.as_ref())
        {
            Some(Scan::Changes(set)) => (
                set.source.label(),
                Some(set.totals()),
                set.source == ChangeSource::Snapshot,
                view::summary(set),
            ),
            _ => (String::new(), None, false, String::new()),
        };
        let total_files = totals.map_or(0, |_| {
            match self
                .diff_panel
                .views
                .get(&tab_id)
                .and_then(|v| v.scan.as_ref())
            {
                Some(Scan::Changes(set)) => set.files.len(),
                _ => 0,
            }
        });

        let button_h = (cell_h + 4. * dpi_scale).min(header_h - 4. * dpi_scale);
        let button_y = header_y + (header_h - button_h) * 0.5;
        let mut right = card.max_x() - pad_x;
        let mut buttons = vec![
            ("\u{00d7}", DiffPanelAction::Close),
            ("\u{f021}", DiffPanelAction::Refresh),
        ];
        if is_snapshot {
            buttons.push(("Reset", DiffPanelAction::ResetBaseline));
        }
        // Offered only when the tab has an agent session to read. The label
        // names what a click shows next.
        let mode = self
            .diff_panel
            .views
            .get(&tab_id)
            .filter(|view| view.session_linked)
            .map(|view| view.mode);
        match mode {
            Some(config::DiffPanelMode::All) => {
                buttons.push(("Session", DiffPanelAction::ToggleSessionFilter))
            }
            Some(config::DiffPanelMode::Session) => {
                buttons.push(("All", DiffPanelAction::ToggleSessionFilter))
            }
            None => {}
        }
        for (label, action) in buttons {
            let label_w = self.chrome_text_width(label, false);
            let button_w = (label_w + 14. * dpi_scale).max(button_h);
            let button_x = right - button_w;
            if button_x < card.origin.x + pad_x {
                break;
            }
            let item_type = UIItemType::DiffPanelButton(action);
            let button_bg = if hovered.as_ref() == Some(&item_type) {
                opaque(sb.pressed_fill)
            } else {
                surface
            };
            if button_bg != surface {
                self.sidebar_rounded_fill(
                    layers,
                    1,
                    euclid::rect(button_x, button_y, button_w, button_h),
                    (10. * dpi_scale).min(button_h * 0.5),
                    button_bg,
                )?;
            }
            self.paint_chrome_text(
                layers,
                label,
                button_x + (button_w - label_w) * 0.5,
                button_y + (button_h - cell_h) * 0.5,
                label_w + 1.,
                contrast_label_color(button_bg, sb.text_active),
                false,
            )?;
            self.ui_items.push(UIItem {
                x: button_x as usize,
                y: button_y as usize,
                width: button_w as usize,
                height: button_h as usize,
                item_type,
            });
            right = button_x - gap;
        }
        if let Some((added, removed)) = totals.filter(|totals| *totals != (0, 0)) {
            for (text, color) in [(format!("-{removed}"), red), (format!("+{added}"), green)] {
                let width = self.chrome_text_width(&text, false);
                if right - width > card.origin.x + pad_x + 8. * cell_w {
                    self.paint_chrome_text(
                        layers,
                        &text,
                        right - width,
                        text_y,
                        width + 1.,
                        lerp_rgba(color, sb.text_active, 0.25),
                        false,
                    )?;
                    right -= width + sp;
                }
            }
        }
        let title = "Changes";
        let title_x = card.origin.x + pad_x;
        let title_w = self.chrome_text_width(title, true);
        self.paint_chrome_text(
            layers,
            title,
            title_x,
            text_y,
            (right - title_x).max(0.),
            sb.text_active,
            true,
        )?;
        let source_x = title_x + title_w + sp * 1.5;
        if !source.is_empty() && right - source_x >= 3. * cell_w {
            self.paint_chrome_text(
                layers,
                &source,
                source_x,
                text_y,
                right - source_x,
                sb.text_meta,
                false,
            )?;
        }

        let divider_y = header_y + header_h;
        self.filled_rectangle(
            layers,
            1,
            euclid::rect(
                card.origin.x + stroke,
                divider_y,
                card.size.width - stroke * 2.,
                stroke,
            ),
            opaque(sb.divider),
        )?;

        // Body: one scrolling column of file headers and their diff lines.
        let scroll_gutter = 8. * dpi_scale;
        let body_x = card.origin.x + stroke;
        // The set in one line, above the list it sums up.
        let mut body_y = divider_y + stroke;
        if !summary.is_empty() {
            let summary_h = (cell_h + 8. * dpi_scale).ceil();
            self.paint_chrome_text(
                layers,
                &summary,
                body_x + pad_x - stroke,
                body_y + (summary_h - cell_h) * 0.5,
                (card.size.width - pad_x * 2.).max(0.),
                sb.text_idle,
                false,
            )?;
            body_y += summary_h;
        }
        if !chips.is_empty() {
            let chip_h = (cell_h + 6. * dpi_scale).ceil();
            let chip_gap = 6. * dpi_scale;
            let chip_pad = 8. * dpi_scale;
            // Rounded squares like every other control, not pills.
            let chip_radius = (6. * dpi_scale).min(chip_h * 0.5);
            let strip_x = body_x + pad_x - stroke;
            let strip_w = (card.size.width - pad_x * 2.).max(0.);
            // letter, space, name, then " +a" and " -r" when non-zero.
            let counts = |added: usize, removed: usize| {
                let mut parts = Vec::new();
                if added > 0 {
                    parts.push((format!("+{added}"), green));
                }
                if removed > 0 {
                    parts.push((format!("-{removed}"), red));
                }
                parts
            };
            let fresh_w = self.chrome_text_width("\u{2022}", true) + sp;
            let widths: Vec<f32> = chips
                .iter()
                .map(|(status, name, added, removed, fresh)| {
                    let count_w: f32 = counts(*added, *removed)
                        .iter()
                        .map(|(text, _)| self.chrome_text_width(text, false) + sp)
                        .sum();
                    (self.chrome_text_width(status.letter(), true)
                        + sp
                        + self.chrome_text_width(name, false)
                        + count_w
                        + if *fresh { fresh_w } else { 0. }
                        + chip_pad * 2.)
                        .ceil()
                })
                .collect();
            // Room for "+999 · less", the widest the marker gets.
            let more_w = self.chrome_text_width("+999 \u{00b7} less", false).ceil() + chip_pad * 2.;
            // Opened, the index shows every file, short only of leaving the
            // diffs a few rows to stand on.
            let max_rows = if chips_expanded {
                let room = card.max_y() - body_y - 6. * cell_h;
                ((room / (chip_h + chip_gap)) as usize).max(MAX_CHIP_ROWS)
            } else {
                MAX_CHIP_ROWS
            };
            let flow = view::flow_chips(&widths, strip_w, chip_gap, max_rows, more_w);
            let chip_bg = opaque(lerp_rgba(sb.surface, sb.text_active, 0.09));
            let chip_hover_bg = opaque(lerp_rgba(sb.surface, sb.text_active, 0.2));
            for (index, ((row, x), (status, name, added, removed, fresh))) in
                flow.placed.iter().zip(&chips).enumerate()
            {
                let item_type = UIItemType::DiffPanelChip { index };
                let bg = if hovered.as_ref() == Some(&item_type) {
                    chip_hover_bg
                } else {
                    chip_bg
                };
                let chip_x = strip_x + x;
                let chip_y = body_y + *row as f32 * (chip_h + chip_gap);
                let chip_w = widths[index].min(strip_w);
                self.sidebar_rounded_fill(
                    layers,
                    1,
                    euclid::rect(chip_x, chip_y, chip_w, chip_h),
                    chip_radius,
                    bg,
                )?;
                let ty = chip_y + (chip_h - cell_h) * 0.5;
                let right_limit = chip_x + chip_w - chip_pad;
                let mut tx = chip_x + chip_pad;
                if *fresh {
                    self.paint_chrome_text(layers, "\u{2022}", tx, ty, fresh_w - sp, amber, true)?;
                    tx += fresh_w;
                }
                let status_color = match status {
                    FileStatus::Added => green,
                    FileStatus::Deleted | FileStatus::Conflicted => red,
                    FileStatus::Modified | FileStatus::Renamed => amber,
                };
                let letter_w = self.chrome_text_width(status.letter(), true);
                self.paint_chrome_text(
                    layers,
                    status.letter(),
                    tx,
                    ty,
                    letter_w + 1.,
                    lerp_rgba(status_color, sb.text_active, 0.25),
                    true,
                )?;
                tx += letter_w + sp;
                let count_parts = counts(*added, *removed);
                let count_w: f32 = count_parts
                    .iter()
                    .map(|(text, _)| self.chrome_text_width(text, false) + sp)
                    .sum();
                let name_w = (right_limit - count_w - tx).max(0.);
                self.paint_chrome_text(
                    layers,
                    &self.chrome_elide_start(name, name_w, false),
                    tx,
                    ty,
                    name_w + 1.,
                    sb.text_active,
                    false,
                )?;
                tx = right_limit - count_w + sp;
                for (text, color) in count_parts {
                    let width = self.chrome_text_width(&text, false);
                    if tx + width <= right_limit + 1. {
                        self.paint_chrome_text(
                            layers,
                            &text,
                            tx,
                            ty,
                            width + 1.,
                            lerp_rgba(color, sb.text_active, 0.25),
                            false,
                        )?;
                    }
                    tx += width + sp;
                }
                self.ui_items.push(UIItem {
                    x: chip_x as usize,
                    y: chip_y as usize,
                    width: chip_w as usize,
                    height: chip_h as usize,
                    item_type,
                });
            }
            // The marker ending the strip: "+N more" opens the whole index,
            // "less" closes it again.
            let hidden = flow.hidden + total_files.saturating_sub(chips.len());
            let marker = match flow.more_at {
                // Open and still not all visible: the click closes it, so say so.
                Some((row, x)) if chips_expanded => {
                    Some((row, x, format!("+{hidden} \u{00b7} less")))
                }
                Some((row, x)) => Some((row, x, format!("+{hidden} more"))),
                None if chips_expanded => {
                    let (row, x) = match flow.placed.last() {
                        Some((row, x)) => {
                            let end = x + widths[flow.placed.len() - 1].min(strip_w) + chip_gap;
                            if end + more_w > strip_w {
                                (row + 1, 0.)
                            } else {
                                (*row, end)
                            }
                        }
                        None => (0, 0.),
                    };
                    Some((row, x, "less".to_string()))
                }
                None => None,
            };
            let mut rows_used = flow.rows;
            if let Some((row, x, label)) = marker {
                rows_used = rows_used.max(row + 1);
                let item_type = UIItemType::DiffPanelButton(DiffPanelAction::ToggleChips);
                let bg = if hovered.as_ref() == Some(&item_type) {
                    chip_hover_bg
                } else {
                    surface
                };
                let marker_x = strip_x + x;
                let marker_y = body_y + row as f32 * (chip_h + chip_gap);
                let label_w = self.chrome_text_width(&label, false).ceil();
                let marker_w = (label_w + chip_pad * 2.).min((strip_w - x).max(0.));
                // Outlined rather than filled: it is a control, not a file.
                self.sidebar_rounded_fill(
                    layers,
                    1,
                    euclid::rect(marker_x, marker_y, marker_w, chip_h),
                    chip_radius,
                    opaque(lerp_rgba(sb.surface, sb.text_meta, 0.5)),
                )?;
                self.sidebar_rounded_fill(
                    layers,
                    1,
                    euclid::rect(
                        marker_x + stroke,
                        marker_y + stroke,
                        (marker_w - stroke * 2.).max(1.),
                        (chip_h - stroke * 2.).max(1.),
                    ),
                    (chip_radius - stroke).max(0.),
                    bg,
                )?;
                self.paint_chrome_text(
                    layers,
                    &label,
                    marker_x + chip_pad,
                    marker_y + (chip_h - cell_h) * 0.5,
                    (marker_w - chip_pad * 2.).max(0.) + 1.,
                    sb.text_idle,
                    false,
                )?;
                self.ui_items.push(UIItem {
                    x: marker_x as usize,
                    y: marker_y as usize,
                    width: marker_w as usize,
                    height: chip_h as usize,
                    item_type,
                });
            }
            body_y += rows_used as f32 * (chip_h + chip_gap) + chip_gap * 0.5;
        }
        let body_w = (card.size.width - stroke * 2. - scroll_gutter).max(0.);
        let body_h = (card.max_y() - radius * 0.5 - body_y).max(0.);
        let row_h = cell_h + (2. * dpi_scale).round();
        let visible = (body_h / row_h) as usize;
        self.diff_panel.visible_rows.set(visible);

        let inset = 6. * dpi_scale;
        let long_lines = self.config.diff_panel.long_lines;
        let mut message: Vec<String> = Vec::new();
        let mut rows: Vec<PaintRow> = Vec::new();
        let (mut total_rows, mut scroll, mut digits) = (0, 0, 1);
        let (mut h_scroll, mut h_max, mut text_cols) = (0, 0, 1);
        match self.diff_panel.views.get_mut(&tab_id) {
            None | Some(PaneView { scan: None, .. }) => {
                message.push("Reading changes\u{2026}".into())
            }
            Some(PaneView {
                scan: Some(Scan::Unavailable(reason)),
                ..
            }) => message.push(reason.clone()),
            Some(view) => {
                let Some(Scan::Changes(set)) = &view.scan else {
                    unreachable!("the other scan states were matched above");
                };
                // Columns a line's text gets: the body less the insets, the
                // two line-number columns and the marker (see `PaintRow::Line`).
                let gutter_cols = view.digits * 2 + 1;
                text_cols = ((body_w - inset * 2.) / cell_w - (gutter_cols + 3) as f32)
                    .floor()
                    .max(1.) as usize;
                let line_chars = |row: &Row| match *row {
                    Row::Line { file, hunk, line } => {
                        view::display_chars(&set.files[file].hunks[hunk].lines[line].text)
                    }
                    _ => 0,
                };
                let max = view::max_scroll(view.rows.len(), visible, |row| match long_lines {
                    DiffPanelLongLines::Wrap => {
                        view::wrapped_rows(line_chars(&view.rows[row]), text_cols)
                    }
                    DiffPanelLongLines::Scroll | DiffPanelLongLines::Clip => 1,
                });
                self.diff_panel.max_scroll.set(max);
                let scroll_to = view.scroll.min(max);
                if long_lines == DiffPanelLongLines::Scroll {
                    let widest = view
                        .rows
                        .iter()
                        .skip(scroll_to)
                        .take(visible)
                        .map(line_chars)
                        .max()
                        .unwrap_or(0);
                    h_max = widest.saturating_sub(text_cols);
                    h_scroll = view.h_scroll.min(h_max);
                }
                self.diff_panel.h_max.set(h_max);
                view.scroll = scroll_to;
                view.h_scroll = h_scroll;
                total_rows = view.rows.len();
                scroll = view.scroll;
                digits = view.digits;
                if set.files.is_empty() {
                    message.push("No changes".into());
                }
                // Name the agents beside each file only when there is more
                // than one to tell apart.
                let tag_agents = {
                    let mut seen: HashSet<&str> = HashSet::new();
                    set.files
                        .iter()
                        .flat_map(|file| file.agents.iter())
                        .any(|agent| seen.insert(agent.as_str()) && seen.len() > 1)
                };
                message.extend(set.note.clone());
                // Fill the view's screen rows; a wrapped line takes several.
                for row in view.rows.iter().skip(scroll) {
                    if rows.len() >= visible {
                        break;
                    }
                    rows.push(match *row {
                        Row::File(index) => {
                            let file = &set.files[index];
                            PaintRow::File {
                                index,
                                status: file.status,
                                path: match &file.old_path {
                                    Some(old) => format!("{old} \u{2192} {}", file.path),
                                    None => file.path.clone(),
                                },
                                added: file.added,
                                removed: file.removed,
                                collapsed: view.collapsed.contains(&file.path),
                                agents: if tag_agents {
                                    file.agents.join(", ")
                                } else {
                                    String::new()
                                },
                            }
                        }
                        Row::Gap => PaintRow::Gap,
                        Row::Line { file, hunk, line } => {
                            let line = &set.files[file].hunks[hunk].lines[line];
                            let text = view::display_text(&line.text);
                            let text = match long_lines {
                                DiffPanelLongLines::Wrap => {
                                    let mut pieces =
                                        view::wrap_pieces(&text, text_cols).into_iter();
                                    let first = pieces.next().unwrap_or_default();
                                    rows.push(PaintRow::Line {
                                        kind: line.kind,
                                        old_no: line.old_no,
                                        new_no: line.new_no,
                                        text: first,
                                        continued: false,
                                    });
                                    for piece in pieces.take(visible.saturating_sub(rows.len())) {
                                        rows.push(PaintRow::Line {
                                            kind: line.kind,
                                            old_no: None,
                                            new_no: None,
                                            text: piece,
                                            continued: true,
                                        });
                                    }
                                    continue;
                                }
                                DiffPanelLongLines::Scroll => view::skip_cols(&text, h_scroll),
                                DiffPanelLongLines::Clip => text,
                            };
                            PaintRow::Line {
                                kind: line.kind,
                                old_no: line.old_no,
                                new_no: line.new_no,
                                text,
                                continued: false,
                            }
                        }
                        Row::Note(index) => {
                            PaintRow::Note(set.files[index].note.clone().unwrap_or_default())
                        }
                    });
                }
            }
        }

        let mut y = body_y;
        if rows.is_empty() {
            y += gap;
            for text in &message {
                if y + cell_h > body_y + body_h {
                    break;
                }
                self.paint_chrome_text(
                    layers,
                    text,
                    body_x + pad_x,
                    y,
                    (body_w - pad_x * 2.).max(0.),
                    sb.text_meta,
                    false,
                )?;
                y += row_h;
            }
        }

        let file_bg = opaque(lerp_rgba(sb.surface, sb.text_active, 0.07));
        let file_hover_bg = opaque(lerp_rgba(sb.surface, sb.text_active, 0.14));
        let added_bg = opaque(lerp_rgba(sb.surface, green, 0.16));
        let removed_bg = opaque(lerp_rgba(sb.surface, red, 0.16));
        let text_dy = (row_h - cell_h) * 0.5;
        let gutter_w = (digits * 2 + 1) as f32 * cell_w;
        for row in rows {
            match row {
                PaintRow::File {
                    index,
                    status,
                    path,
                    added,
                    removed,
                    collapsed,
                    agents,
                } => {
                    let item_type = UIItemType::DiffPanelFile { index };
                    let bg = if hovered.as_ref() == Some(&item_type) {
                        file_hover_bg
                    } else {
                        file_bg
                    };
                    // A file's row is a control like a sidebar row: rounded,
                    // and clear of the card's edge.
                    let row_inset = (3. * dpi_scale).round();
                    self.sidebar_rounded_fill(
                        layers,
                        1,
                        euclid::rect(
                            body_x + row_inset,
                            y,
                            (body_w - row_inset * 2.).max(1.),
                            row_h,
                        ),
                        (6. * dpi_scale).min(row_h * 0.5),
                        bg,
                    )?;
                    let mut x = body_x + inset + row_inset;
                    let chevron = if collapsed { "\u{25b8}" } else { "\u{25be}" };
                    let chevron_w = self.chrome_text_width(chevron, false).max(cell_w);
                    self.paint_chrome_text(
                        layers,
                        chevron,
                        x,
                        y + text_dy,
                        chevron_w,
                        sb.text_meta,
                        false,
                    )?;
                    x += chevron_w + sp;
                    let status_color = match status {
                        FileStatus::Added => green,
                        FileStatus::Deleted | FileStatus::Conflicted => red,
                        FileStatus::Modified | FileStatus::Renamed => amber,
                    };
                    let letter_w = self.chrome_text_width(status.letter(), true);
                    self.paint_chrome_text(
                        layers,
                        status.letter(),
                        x,
                        y + text_dy,
                        letter_w + 1.,
                        lerp_rgba(status_color, sb.text_active, 0.25),
                        true,
                    )?;
                    x += letter_w + sp;
                    let mut row_right = body_x + body_w - inset - row_inset;
                    for (count, sign, color) in [(removed, '-', red), (added, '+', green)] {
                        if count == 0 {
                            continue;
                        }
                        let text = format!("{sign}{count}");
                        let width = self.chrome_text_width(&text, false);
                        if row_right - width < x + 6. * cell_w {
                            continue;
                        }
                        self.paint_chrome_text(
                            layers,
                            &text,
                            row_right - width,
                            y + text_dy,
                            width + 1.,
                            lerp_rgba(color, sb.text_active, 0.25),
                            false,
                        )?;
                        row_right -= width + sp;
                    }
                    // Who touched it, dimmed, while the path keeps room for
                    // its file name.
                    if !agents.is_empty() {
                        let room = (row_right - x).max(0.);
                        let width = self
                            .chrome_text_width(&agents, false)
                            .min(180. * dpi_scale)
                            .min(room - 16. * cell_w);
                        if width >= 4. * cell_w {
                            self.paint_chrome_text(
                                layers,
                                &agents,
                                row_right - width,
                                y + text_dy,
                                width + 1.,
                                sb.text_meta,
                                false,
                            )?;
                            row_right -= width + sp;
                        }
                    }
                    let path_w = (row_right - x).max(0.);
                    self.paint_chrome_text(
                        layers,
                        &self.chrome_elide_start(&path, path_w, false),
                        x,
                        y + text_dy,
                        path_w + 1.,
                        sb.text_active,
                        false,
                    )?;
                    self.ui_items.push(UIItem {
                        x: body_x as usize,
                        y: y as usize,
                        width: body_w as usize,
                        height: row_h as usize,
                        item_type,
                    });
                }
                PaintRow::Gap => {
                    self.diff_panel_text(
                        layers,
                        "\u{22ef}",
                        body_x + inset + gutter_w + cell_w,
                        y + text_dy,
                        cell_w,
                        sb.text_meta,
                        surface,
                        false,
                    )?;
                }
                PaintRow::Note(note) => {
                    self.paint_chrome_text(
                        layers,
                        &note,
                        body_x + inset + cell_w * 4.,
                        y + text_dy,
                        (body_w - inset * 2. - cell_w * 4.).max(0.),
                        sb.text_meta,
                        false,
                    )?;
                }
                PaintRow::Line {
                    kind,
                    old_no,
                    new_no,
                    text,
                    continued,
                } => {
                    let (bg, marker, marker_color) = match kind {
                        LineKind::Added => (added_bg, "+", green),
                        LineKind::Removed => (removed_bg, "-", red),
                        LineKind::Context => (surface, " ", sb.text_meta),
                    };
                    let marker = if continued { " " } else { marker };
                    if kind != LineKind::Context {
                        self.filled_rectangle(
                            layers,
                            1,
                            euclid::rect(body_x, y, body_w, row_h),
                            bg,
                        )?;
                    }
                    let number = |no: Option<u32>| match no {
                        Some(no) => format!("{no:>digits$}"),
                        None => " ".repeat(digits),
                    };
                    let mut x = body_x + inset;
                    self.diff_panel_text(
                        layers,
                        &format!("{} {}", number(old_no), number(new_no)),
                        x,
                        y + text_dy,
                        gutter_w,
                        sb.text_meta,
                        bg,
                        false,
                    )?;
                    x += gutter_w + cell_w;
                    self.diff_panel_text(
                        layers,
                        marker,
                        x,
                        y + text_dy,
                        cell_w,
                        lerp_rgba(marker_color, sb.text_active, 0.25),
                        bg,
                        true,
                    )?;
                    x += cell_w * 2.;
                    self.diff_panel_text(
                        layers,
                        &text,
                        x,
                        y + text_dy,
                        (body_x + body_w - inset - x).max(0.),
                        if kind == LineKind::Context {
                            sb.text_idle
                        } else {
                            sb.text_active
                        },
                        bg,
                        false,
                    )?;
                }
            }
            y += row_h;
        }

        // Where in the list the visible rows are.
        if total_rows > visible && visible > 0 {
            let thumb_w = 3. * dpi_scale;
            let thumb_h = (body_h * visible as f32 / total_rows as f32).max(24. * dpi_scale);
            let travel = (body_h - thumb_h).max(0.);
            let thumb_y = body_y + travel * scroll as f32 / (total_rows - visible) as f32;
            self.sidebar_pill_fill(
                layers,
                1,
                euclid::rect(
                    body_x + body_w + (scroll_gutter - thumb_w) * 0.5,
                    thumb_y,
                    thumb_w,
                    thumb_h.min(body_h),
                ),
                thumb_w * 0.5,
                opaque(lerp_rgba(sb.surface, sb.text_active, 0.3)),
            )?;
        }
        // How far the diff is scrolled sideways, along the body's bottom.
        if h_max > 0 && body_w > 0. {
            let thumb_h = 3. * dpi_scale;
            let share = text_cols as f32 / (text_cols + h_max) as f32;
            let thumb_w = (body_w * share).max(24. * dpi_scale).min(body_w);
            let thumb_x = body_x + (body_w - thumb_w) * h_scroll as f32 / h_max as f32;
            self.sidebar_pill_fill(
                layers,
                1,
                euclid::rect(thumb_x, body_y + body_h - thumb_h - 1., thumb_w, thumb_h),
                thumb_h * 0.5,
                opaque(lerp_rgba(sb.surface, sb.text_active, 0.3)),
            )?;
        }

        // Draggable edges: the one facing the terminal, the bottom, and the
        // corner between them. A pill marks whichever the pointer is on.
        let start_reserved = self.diff_panel_reserved_width();
        let inner_x = match position {
            DiffPanelPosition::Left => geometry.right() - grip,
            DiffPanelPosition::Right => geometry.x,
        };
        let bottom_y = geometry.bottom() - grip;
        let active_edge = self
            .dragging
            .as_ref()
            .map(|(item, _)| &item.item_type)
            .or(self.last_ui_item.as_ref().map(|item| &item.item_type))
            .and_then(|item_type| match item_type {
                UIItemType::DiffPanelResize { edge, .. } => Some(*edge),
                _ => None,
            });
        let pill = opaque(lerp_rgba(sb.surface, sb.text_active, 0.55));
        let pill_thickness = (3. * dpi_scale).min(grip);
        let pill_length = 36. * dpi_scale;
        if matches!(
            active_edge,
            Some(DiffPanelEdge::Width | DiffPanelEdge::Corner)
        ) {
            self.sidebar_pill_fill(
                layers,
                1,
                euclid::rect(
                    inner_x + (grip - pill_thickness) * 0.5,
                    geometry.y + (geometry.height - pill_length) * 0.5,
                    pill_thickness,
                    pill_length.min(geometry.height),
                ),
                pill_thickness * 0.5,
                pill,
            )?;
        }
        if matches!(
            active_edge,
            Some(DiffPanelEdge::Height | DiffPanelEdge::Corner)
        ) {
            self.sidebar_pill_fill(
                layers,
                1,
                euclid::rect(
                    geometry.x + (geometry.width - pill_length) * 0.5,
                    bottom_y + (grip - pill_thickness) * 0.5,
                    pill_length.min(geometry.width),
                    pill_thickness,
                ),
                pill_thickness * 0.5,
                pill,
            )?;
        }

        let mut push_grip = |x: f32, y: f32, width: f32, height: f32, edge: DiffPanelEdge| {
            self.ui_items.push(UIItem {
                x: x.max(0.) as usize,
                y: y.max(0.) as usize,
                width: width.max(1.) as usize,
                height: height.max(1.) as usize,
                item_type: UIItemType::DiffPanelResize {
                    edge,
                    start_reserved,
                },
            });
        };
        push_grip(
            inner_x,
            geometry.y,
            grip,
            geometry.height,
            DiffPanelEdge::Width,
        );
        push_grip(
            geometry.x,
            bottom_y,
            geometry.width,
            grip,
            DiffPanelEdge::Height,
        );
        // Last, so the corner wins where the two edges cross.
        let corner = grip * 2.;
        let corner_x = match position {
            DiffPanelPosition::Left => geometry.right() - corner,
            DiffPanelPosition::Right => geometry.x,
        };
        push_grip(
            corner_x,
            geometry.bottom() - corner,
            corner,
            corner,
            DiffPanelEdge::Corner,
        );

        Ok(())
    }
}
