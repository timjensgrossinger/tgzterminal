use crate::background::{BackgroundLayer, Gradient};
use crate::bell::{AudibleBell, EasingFunction, VisualBell};
use crate::color::{
    ColorSchemeFile, HsbTransform, Palette, SrgbaTuple, TabBarStyle, WindowFrameConfig,
};
use crate::daemon::DaemonOptions;
use crate::exec_domain::ExecDomain;
use crate::font::{
    AllowSquareGlyphOverflow, DisplayPixelGeometry, FontLocatorSelection, FontRasterizerSelection,
    FontShaperSelection, FreeTypeLoadFlags, FreeTypeLoadTarget, StyleRule, TextStyle,
};
use crate::frontend::FrontEndSelection;
use crate::keyassignment::{
    KeyAssignment, KeyTable, KeyTableEntry, KeyTables, MouseEventTrigger, SpawnCommand,
};
use crate::keys::{Key, LeaderKey, Mouse};
use crate::lua::make_lua_context;
use crate::ssh::{SshBackend, SshDomain};
use crate::tls::{TlsDomainClient, TlsDomainServer};
use crate::units::Dimension;
use crate::unix::UnixDomain;
use crate::wsl::WslDomain;
use crate::{
    default_one_point_oh, default_one_point_oh_f64, default_true,
    default_win32_acrylic_accent_color, CellWidth, GpuInfo, IntegratedTitleButtonColor,
    KeyMapPreference, LoadedConfig, MouseEventTriggerMods, RgbaColor, SerialDomain, SystemBackdrop,
    WebGpuPowerPreference, CONFIG_DIRS, CONFIG_FILE_OVERRIDE, CONFIG_OVERRIDES, CONFIG_SKIP,
    HOME_DIR,
};
use anyhow::Context;
use luahelper::impl_lua_conversion_dynamic;
use mlua::FromLua;
use portable_pty::CommandBuilder;
use std::collections::{BTreeMap, HashMap};
use std::ffi::OsStr;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::Duration;
use termwiz::hyperlink;
use termwiz::surface::CursorShape;
use wezterm_bidi::ParagraphDirectionHint;
use wezterm_config_derive::ConfigMeta;
use wezterm_dynamic::{FromDynamic, ToDynamic};
use wezterm_input_types::{
    IntegratedTitleButton, IntegratedTitleButtonAlignment, IntegratedTitleButtonStyle, Modifiers,
    UIKeyCapRendering, WindowDecorations,
};
use wezterm_term::config::ScrollEmulation;
use wezterm_term::TerminalSize;

/// A button of the sidebar footer; see `sidebar_footer`.
///
/// In Lua a button is a string: a plain name (`'Worktree'`, `'Usage'`), or
/// `'agent:<adapter>'`, `'agent-tab:<adapter>'`, `'custom:<id>'` for the
/// ones that name something.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SidebarFooterItem {
    /// Worktree (file tree) toggle.
    Worktree,
    /// Changes panel toggle.
    Changes,
    /// Agent toolbelt toggle.
    Toolbelt,
    /// Secure Keyboard Entry lock (macOS).
    SecureInput,
    /// Agent launcher.
    Agent,
    /// SSH quick-launch.
    Ssh,
    /// New tab.
    NewTab,
    /// Recent agent sessions.
    Sessions,
    /// Usage and limits.
    Usage,
    /// The Settings tab.
    Settings,
    /// The command palette.
    CommandPalette,
    /// Split the active pane, new pane on the right.
    SplitRight,
    /// Split the active pane, new pane below.
    SplitDown,
    /// The Tower tab (builds with Tower only).
    Tower,
    /// The host menu, narrowed to mosh hosts.
    Mosh,
    /// The host menu, narrowed to Eternal Terminal hosts.
    Et,
    /// The pane layout menu: presets and Balance.
    Layouts,
    /// `agent:<adapter>`: start that agent where the launcher would.
    AgentLaunch(&'static str),
    /// `agent-tab:<adapter>`: start that agent in a tab of its own.
    AgentTab(&'static str),
    /// `custom:<id>`: the `sidebar_buttons` entry of that name.
    Custom(&'static str),
}

/// `text` as a string that lives as long as the process. Footer buttons
/// that name an adapter or a custom button stay `Copy` this way; each
/// distinct name is kept once, and there are only as many as the config and
/// the installed agents mention.
fn intern_footer_name(text: &str) -> &'static str {
    static NAMES: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());
    let mut names = NAMES
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(known) = names.iter().find(|known| **known == text) {
        return known;
    }
    let leaked: &'static str = Box::leak(text.to_string().into_boxed_str());
    names.push(leaked);
    leaked
}

impl SidebarFooterItem {
    /// The buttons without a name of their own to carry: the variant, as
    /// Lua spells it, and the state-file spelling.
    pub const PLAIN: [(Self, &'static str, &'static str); 17] = [
        (Self::Worktree, "Worktree", "worktree"),
        (Self::Changes, "Changes", "changes"),
        (Self::Toolbelt, "Toolbelt", "toolbelt"),
        (Self::SecureInput, "SecureInput", "lock"),
        (Self::Agent, "Agent", "agent"),
        (Self::Ssh, "Ssh", "ssh"),
        (Self::NewTab, "NewTab", "new_tab"),
        (Self::Sessions, "Sessions", "sessions"),
        (Self::Usage, "Usage", "usage"),
        (Self::Settings, "Settings", "settings"),
        (Self::CommandPalette, "CommandPalette", "command_palette"),
        (Self::SplitRight, "SplitRight", "split_right"),
        (Self::SplitDown, "SplitDown", "split_down"),
        (Self::Tower, "Tower", "tower"),
        (Self::Mosh, "Mosh", "mosh"),
        (Self::Et, "Et", "et"),
        (Self::Layouts, "Layouts", "layouts"),
    ];

    /// The button's name in the state file, and in Lua for the ones that
    /// name something.
    pub fn name(&self) -> String {
        match self {
            Self::AgentLaunch(id) => format!("agent:{id}"),
            Self::AgentTab(id) => format!("agent-tab:{id}"),
            Self::Custom(id) => format!("custom:{id}"),
            plain => Self::PLAIN
                .iter()
                .find(|(item, _, _)| item == plain)
                .map(|(_, _, name)| name.to_string())
                .unwrap_or_default(),
        }
    }

    /// The button's name as a Lua config writes it.
    pub fn lua_name(&self) -> String {
        Self::PLAIN
            .iter()
            .find(|(item, _, _)| item == self)
            .map(|(_, variant, _)| variant.to_string())
            .unwrap_or_else(|| self.name())
    }

    /// A button by either spelling of its name; plain names in any case and
    /// with or without underscores. `None` for a name nobody has.
    pub fn from_name(name: &str) -> Option<Self> {
        let name = name.trim();
        for (prefix, make) in [
            ("agent-tab:", Self::AgentTab as fn(&'static str) -> Self),
            ("agent:", Self::AgentLaunch),
            ("custom:", Self::Custom),
        ] {
            if let Some(id) = name.strip_prefix(prefix) {
                let id = id.trim();
                return (!id.is_empty()).then(|| make(intern_footer_name(id)));
            }
        }
        let fold = |text: &str| -> String {
            text.chars()
                .filter(|c| *c != '_')
                .flat_map(char::to_lowercase)
                .collect()
        };
        let wanted = fold(name);
        Self::PLAIN
            .iter()
            .find(|(_, variant, state)| fold(variant) == wanted || fold(state) == wanted)
            .map(|(item, _, _)| *item)
    }
}

impl FromDynamic for SidebarFooterItem {
    fn from_dynamic(
        value: &wezterm_dynamic::Value,
        _options: wezterm_dynamic::FromDynamicOptions,
    ) -> Result<Self, wezterm_dynamic::Error> {
        match value {
            wezterm_dynamic::Value::String(name) => Self::from_name(name).ok_or_else(|| {
                wezterm_dynamic::Error::Message(format!(
                    "`{name}` is not a sidebar footer button. Buttons are {}, \
                     `agent:<adapter>`, `agent-tab:<adapter>` and `custom:<id>`",
                    Self::PLAIN
                        .iter()
                        .map(|(_, variant, _)| format!("`{variant}`"))
                        .collect::<Vec<_>>()
                        .join(", ")
                ))
            }),
            other => Err(wezterm_dynamic::Error::NoConversion {
                source_type: other.variant_name().to_string(),
                dest_type: "SidebarFooterItem",
            }),
        }
    }
}

impl ToDynamic for SidebarFooterItem {
    fn to_dynamic(&self) -> wezterm_dynamic::Value {
        wezterm_dynamic::Value::String(self.lua_name())
    }
}

/// A button of your own for the sidebar footer; see `sidebar_buttons`.
#[derive(Debug, Clone, Default, PartialEq, FromDynamic, ToDynamic)]
pub struct SidebarButtonConfig {
    /// The text on the button. Unset, the button shows its name.
    #[dynamic(default)]
    pub label: String,

    /// One glyph drawn before the label, and alone when the button is too
    /// narrow for text. A glyph of the bundled Symbols Nerd Font shows on
    /// every platform.
    #[dynamic(default)]
    pub icon: Option<String>,

    /// A command line, run in a new tab; split into words the way a shell
    /// would, without running one.
    #[dynamic(default)]
    pub command: Option<String>,

    /// Any key assignment, e.g. `wezterm.action.ShowLauncher`. Used when
    /// there is no `command`.
    #[dynamic(default)]
    pub action: Option<KeyAssignment>,
}

impl SidebarButtonConfig {
    /// Whether the button has anything to do; one that does not is not
    /// offered.
    pub fn is_usable(&self) -> bool {
        self.command
            .as_deref()
            .is_some_and(|command| !command.trim().is_empty())
            || self.action.is_some()
    }
}

/// Colours of the fork's chrome: the sidebar and everything drawn like it
/// (menus, the tab palette and dialogs, the Worktree and Changes panels, the
/// Settings tab). Every key is optional; an unset one keeps the colour the
/// `sidebar_theme` derives, so a single override does not have to restate
/// the rest. Colours are anything `colors` accepts, e.g. `"#58a6ff"`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, FromDynamic, ToDynamic)]
pub struct SidebarColorsConfig {
    /// Background of the sidebar and of the panels.
    #[dynamic(default)]
    pub background: Option<RgbaColor>,
    /// Resting fill of a row or button.
    #[dynamic(default)]
    pub row: Option<RgbaColor>,
    /// Fill of the active tab's row.
    #[dynamic(default)]
    pub row_active: Option<RgbaColor>,
    /// Fill under the pointer.
    #[dynamic(default)]
    pub row_hover: Option<RgbaColor>,
    /// Fill while pressed.
    #[dynamic(default)]
    pub row_pressed: Option<RgbaColor>,
    /// Fill behind a row whose agent is working.
    #[dynamic(default)]
    pub row_working: Option<RgbaColor>,
    /// Search and text fields.
    #[dynamic(default)]
    pub field: Option<RgbaColor>,
    /// A text field being typed in.
    #[dynamic(default)]
    pub field_focused: Option<RgbaColor>,
    /// The line between the sidebar and the terminal, and between sections.
    #[dynamic(default)]
    pub divider: Option<RgbaColor>,
    /// Edge of menus and floating cards.
    #[dynamic(default)]
    pub menu_border: Option<RgbaColor>,
    /// Main text: titles, the active tab.
    #[dynamic(default)]
    pub text: Option<RgbaColor>,
    /// Text of rows that are not active.
    #[dynamic(default)]
    pub text_idle: Option<RgbaColor>,
    /// Second lines, hints, counts.
    #[dynamic(default)]
    pub text_meta: Option<RgbaColor>,
    /// The accent: focus, the active rail, selections, quota bars with room
    /// left. Also the default for `new_tab` and `ring_running`. Takes
    /// precedence over `agent_ui.animations.colors.ring_b`.
    #[dynamic(default)]
    pub accent: Option<RgbaColor>,
    /// "This agent needs you": waiting dots, the waiting glow, full quota
    /// bars. Also the default for `ring_waiting`.
    #[dynamic(default)]
    pub attention: Option<RgbaColor>,
    /// No longer drawn: the `Σ` button's meter takes the quota bars'
    /// colours. Kept so a config that sets it still loads.
    #[dynamic(default)]
    pub quota: Option<RgbaColor>,
    /// Fill of the `+ New Tab` button. Default: `accent`.
    #[dynamic(default)]
    pub new_tab: Option<RgbaColor>,
    /// Label of the `+ New Tab` button. Default: black or white, whichever
    /// reads on `new_tab`.
    #[dynamic(default)]
    pub new_tab_text: Option<RgbaColor>,
    /// The ring around whatever has keyboard focus. Default: a soft
    /// lavender, apart from the accent and attention and never white, so it
    /// shows on any button without glaring in a dark room.
    #[dynamic(default)]
    pub focus_ring: Option<RgbaColor>,
    /// The unfilled track of a tab's context ring.
    #[dynamic(default)]
    pub ring_track: Option<RgbaColor>,
    /// The arc turning on a tab's ring while its agent works. Default:
    /// `accent`.
    #[dynamic(default)]
    pub ring_running: Option<RgbaColor>,
    /// A tab's ring while its agent waits for you. Default: `attention`.
    #[dynamic(default)]
    pub ring_waiting: Option<RgbaColor>,
}

/// How the sidebar groups its tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromDynamic, ToDynamic)]
pub enum SidebarTabGrouping {
    /// A new tab joins the group of the project folder it starts in. It
    /// stays there when it changes folder; tabs can still be moved by hand.
    Auto,
    /// Tabs are only grouped by hand.
    Manual,
    /// One flat list, no group headers.
    Off,
}

impl Default for SidebarTabGrouping {
    fn default() -> Self {
        Self::Auto
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, FromDynamic, ToDynamic)]
pub enum SidebarPosition {
    Left,
    Right,
}

fn default_sidebar_footer_max_per_row() -> usize {
    5
}

/// Points, like the other chrome font sizes: 13 px on a 72-dpi-per-1x mac,
/// about the same on the 96-dpi baseline everywhere else.
fn default_sidebar_font_size() -> f64 {
    if cfg!(target_os = "macos") {
        13.0
    } else {
        10.0
    }
}

impl Default for SidebarPosition {
    fn default() -> Self {
        Self::Left
    }
}

/// Where the sidebar takes its colours from.
///
/// `Auto` (the default) prefers `tab_bar` when the colour scheme defines it,
/// falls back to the window `background`/`foreground` pair, and only uses the
/// fork's own near-black scheme when neither is configured.
/// `FollowColorScheme` is the explicit spelling of that same behaviour, for a
/// config that wants to state the intent rather than rely on the default.
/// `Modern` pins the near-black scheme regardless of what the colour scheme
/// defines.
/// `Brand` pins the chrome of whatever brand the build was compiled with: a dark
/// neutral base tinted with `BRAND_NEUTRAL`, `BRAND_ACCENT` for active/focus,
/// `BRAND_ATTENTION` for attention (see `brand.rs`). Like every other variant it
/// is chrome only — terminal colours are never touched.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromDynamic, ToDynamic)]
pub enum SidebarTheme {
    Auto,
    Modern,
    FollowColorScheme,
    Brand,
}

impl Default for SidebarTheme {
    /// A build compiled with a brand palette defaults to its own chrome; every
    /// other build keeps deriving the sidebar from the user's colour scheme.
    fn default() -> Self {
        if crate::brand::has_palette() {
            Self::Brand
        } else {
            Self::Auto
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, FromDynamic, ToDynamic)]
pub enum SidebarTabDensity {
    Comfortable,
    Compact,
}

impl Default for SidebarTabDensity {
    fn default() -> Self {
        Self::Comfortable
    }
}

/// How the sidebar's `+ New Tab` button is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromDynamic, ToDynamic)]
pub enum SidebarNewTabStyle {
    /// Filled with `sidebar_colors.new_tab` (default: the accent): the one
    /// filled button of the sidebar.
    Filled,
    /// Drawn like the other footer buttons.
    Plain,
}

impl Default for SidebarNewTabStyle {
    fn default() -> Self {
        Self::Filled
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, FromDynamic, ToDynamic)]
pub enum SidebarTabTitleSource {
    Title,
    Command,
    WorkingDirectory,
    GitBranch,
}

impl Default for SidebarTabTitleSource {
    fn default() -> Self {
        Self::Title
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, FromDynamic, ToDynamic)]
pub enum SidebarTabMetadata {
    GitBranch,
    WorkingDirectory,
}

/// Which shell runs the worktree picker's script.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromDynamic, ToDynamic)]
pub enum FileBrowserShellChoice {
    /// Prefer the target pane's own distro, then Git Bash. On Windows this
    /// normally means: an Ubuntu pane runs the picker with Ubuntu's tools.
    Auto,
    /// Always run the picker inside WSL (`file_browser.wsl_distro`, or the
    /// launcher's `wsl_distro`, or the machine's default distro), even when
    /// the target pane is a Windows shell.
    Wsl,
    /// Always run the picker under Git for Windows' bash; unavailable without
    /// Git for Windows.
    GitBash,
}

impl Default for FileBrowserShellChoice {
    fn default() -> Self {
        Self::Auto
    }
}

/// The experimental Tower tab (`tgz-tower/`). Release builds do not contain
/// it; a build made with `TGZ_TOWER=1` does, and still keeps it closed until
/// `enabled` is set.
#[derive(Debug, Clone, Default, FromDynamic, ToDynamic)]
pub struct TowerConfig {
    #[dynamic(default)]
    pub enabled: bool,
}

/// What the Worktree button and `OpenFileBrowser` open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromDynamic, ToDynamic)]
pub enum FileBrowserUi {
    /// The docked folder tree the terminal draws itself. Panes on another
    /// machine (ssh) still get the picker until the panel can list them.
    Panel,
    /// The fzf picker in a split pane.
    Picker,
}

impl Default for FileBrowserUi {
    fn default() -> Self {
        Self::Panel
    }
}

/// Where a file picked in the Worktree panel opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromDynamic, ToDynamic)]
pub enum FileBrowserEditorPlacement {
    /// A split to the right of the pane the panel follows.
    Split,
    /// A new tab.
    Tab,
}

impl Default for FileBrowserEditorPlacement {
    fn default() -> Self {
        Self::Split
    }
}

#[derive(Debug, Clone, FromDynamic, ToDynamic)]
pub struct FileBrowserConfig {
    /// Command used to open a selected file. The file path is appended.
    /// Unset means `vim`.
    #[dynamic(default)]
    pub editor_command: Option<Vec<String>>,

    /// Panel or picker; see [`FileBrowserUi`].
    #[dynamic(default)]
    pub ui: FileBrowserUi,

    /// Where the panel opens a file; see [`FileBrowserEditorPlacement`].
    #[dynamic(default)]
    pub editor_placement: FileBrowserEditorPlacement,

    /// Initial panel width in pixels, calibrated for a 2x (Retina) display;
    /// scales with display density like `sidebar_width_px`. A drag-resize
    /// overrides it and is remembered across restarts.
    #[dynamic(default = "default_file_browser_width_px")]
    pub width_px: usize,

    /// Show names starting with a dot in the panel.
    #[dynamic(default = "default_true")]
    pub show_hidden: bool,

    /// Leave out of the panel what `.gitignore` and friends leave out.
    #[dynamic(default = "default_true")]
    pub respect_gitignore: bool,

    /// `editor_command` opens a window of its own (VS Code, Notepad++):
    /// launch it directly instead of in a split that would only wait for it.
    #[dynamic(default)]
    pub editor_is_gui: bool,

    /// Never read: the picker lists files itself. Kept so configs that set
    /// it still load, with a deprecation warning.
    #[dynamic(
        default = "default_file_browser_list_command",
        deprecated = "this option no longer does anything and will be removed in a future release"
    )]
    pub list_command: Vec<String>,

    /// Percentage of the window assigned to the browser split.
    #[dynamic(default = "default_file_browser_split_size_percent")]
    pub split_size_percent: u8,

    /// Reuse a previously opened editor pane when possible.
    #[dynamic(default = "default_true")]
    pub reuse_editor_pane: bool,

    /// Which shell runs the worktree picker.
    #[dynamic(default)]
    pub shell: FileBrowserShellChoice,

    /// Preferred WSL distro for the picker when the target pane is not a WSL
    /// pane. Falls back to `agent_ui.launcher.wsl_distro`, then the machine's
    /// default distro.
    #[dynamic(default)]
    pub wsl_distro: Option<String>,
}

impl Default for FileBrowserConfig {
    fn default() -> Self {
        Self {
            editor_command: None,
            ui: FileBrowserUi::default(),
            editor_placement: FileBrowserEditorPlacement::default(),
            width_px: default_file_browser_width_px(),
            show_hidden: true,
            respect_gitignore: true,
            editor_is_gui: false,
            list_command: default_file_browser_list_command(),
            split_size_percent: default_file_browser_split_size_percent(),
            reuse_editor_pane: true,
            shell: FileBrowserShellChoice::default(),
            wsl_distro: None,
        }
    }
}

/// The floating per-pane toolbelt strip on panes with no agent.
///
/// Deliberately not inside `agent_ui`: a Copy button on a plain shell is not an
/// agent surface, and a user who sets `agent_ui.enabled = false` to switch off
/// agent awareness must not lose it. Placement is still read from
/// `agent_ui.toolbelt_position` so the strip cannot sit in two places at once.
#[derive(Debug, Clone, FromDynamic, ToDynamic)]
pub struct PaneToolbeltConfig {
    /// Show the Copy icon on the sidebar tab rows of plain shell and ssh panes.
    #[dynamic(default = "default_true")]
    pub shell_copy: bool,
    /// What a left click on the Copy icon copies from a shell or ssh pane.
    #[dynamic(default)]
    pub shell_copy_click: ShellCopyClick,
    /// What a left click on the Copy icon (tab row or agent toolbelt)
    /// copies from an agent pane.
    #[dynamic(default)]
    pub agent_copy_click: AgentCopyClick,
}

impl Default for PaneToolbeltConfig {
    fn default() -> Self {
        Self {
            shell_copy: true,
            shell_copy_click: ShellCopyClick::default(),
            agent_copy_click: AgentCopyClick::default(),
        }
    }
}

/// The copy a left click on a shell pane's Copy icon makes; the same rows
/// as its right-click menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromDynamic, ToDynamic)]
pub enum ShellCopyClick {
    PaneNoSecrets,
    LastOutputNoSecrets,
    Pane,
    LastOutput,
    LastCommandAndOutput,
}

/// The copy a left click on an agent pane's Copy icon makes; the same rows
/// as its right-click menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromDynamic, ToDynamic)]
pub enum AgentCopyClick {
    ConversationNoSecrets,
    LastMessageNoSecrets,
    Conversation,
    LastMessage,
    Markdown,
    Summary,
}

impl Default for ShellCopyClick {
    fn default() -> Self {
        Self::PaneNoSecrets
    }
}

impl Default for AgentCopyClick {
    fn default() -> Self {
        Self::ConversationNoSecrets
    }
}

/// Hide token-shaped strings (API keys, passwords in URLs, ...) on screen and
/// in the pane Copy actions.
///
/// Pattern based and best effort: it recognises the shapes it knows and
/// nothing else. On by default; `enabled = false` turns it off.
#[derive(Debug, Clone, FromDynamic, ToDynamic)]
pub struct SecretMaskingConfig {
    /// Master switch.
    #[dynamic(default = "default_true")]
    pub enabled: bool,
    /// Paint matched secrets as bullets in terminal panes.
    #[dynamic(default = "default_true")]
    pub mask_on_screen: bool,
    /// Redact matched secrets in the plain pane Copy actions too (agent and
    /// shell copy). Off by default: the copy menu offers separate
    /// "(no secrets)" rows, so a plain row copies what its label says. A plain
    /// selection copy is never altered.
    #[dynamic(default)]
    pub redact_copy_actions: bool,
    /// Show a masked secret while the pointer is over it.
    #[dynamic(default = "default_true")]
    pub reveal_on_hover: bool,
    /// Use the built-in rules for well-known token shapes.
    #[dynamic(default = "default_true")]
    pub builtin_patterns: bool,
    /// Extra regular expressions. If a pattern has a capture group, group 1
    /// is the part that is masked; otherwise the whole match is.
    #[dynamic(default)]
    pub patterns: Vec<String>,
}

impl Default for SecretMaskingConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            mask_on_screen: true,
            redact_copy_actions: false,
            reveal_on_hover: true,
            builtin_patterns: true,
            patterns: vec![],
        }
    }
}

/// Which window edge the diff panel docks to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromDynamic, ToDynamic)]
pub enum DiffPanelPosition {
    Left,
    Right,
}

impl Default for DiffPanelPosition {
    fn default() -> Self {
        Self::Right
    }
}

/// What a diff panel that is dragged shorter than the pane does to the
/// terminal beside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromDynamic, ToDynamic)]
pub enum DiffPanelRaisedMode {
    /// The terminal keeps its full width and the panel floats over its top
    /// corner. Only a panel snapped to the bottom or resting on the docked
    /// input strip takes columns away.
    Float,
    /// The panel always takes its columns from the terminal, so nothing is
    /// ever covered; the space under a short panel stays empty.
    Reserve,
    /// By size: a short panel floats, so the text below it keeps the full
    /// width; a tall one takes its columns, so the text moves beside it.
    Auto,
    /// Text flows around the panel like text around a picture in a
    /// document: rows beside it are wrapped on screen two columns short of
    /// it, and rows below it (after a one-row gap) use the full width. The
    /// program keeps its full width; only the display wraps. This holds for
    /// full-screen programs (alternate screen) too: their rows beside the
    /// panel are split the same way.
    Wrap,
}

impl Default for DiffPanelRaisedMode {
    fn default() -> Self {
        Self::Wrap
    }
}

/// What the Changes panel does with a diff line wider than the panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromDynamic, ToDynamic)]
pub enum DiffPanelLongLines {
    /// The line continues on the next rows, under its own text, so the
    /// whole of it can be read without scrolling.
    Wrap,
    /// The line stays on one row; a horizontal wheel (or Shift + wheel)
    /// scrolls the diff sideways, and a bar under it shows where.
    Scroll,
    /// The line is cut at the panel's edge.
    Clip,
}

impl Default for DiffPanelLongLines {
    fn default() -> Self {
        Self::Wrap
    }
}

/// What the Changes panel opens on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromDynamic, ToDynamic)]
pub enum DiffPanelMode {
    /// Only what the agent sessions in the tab changed, each file compared
    /// with its state before an agent touched it. Needs an agent whose
    /// transcript can be read (Claude, Codex); otherwise the panel shows All.
    Session,
    /// Every change in the active pane's working copy.
    All,
}

impl Default for DiffPanelMode {
    fn default() -> Self {
        Self::Session
    }
}

/// The "Changes" panel: working-copy changes for the active pane's directory.
#[derive(Debug, Clone, FromDynamic, ToDynamic)]
pub struct DiffPanelConfig {
    /// Offer the panel at all (toolbelt button, `ToggleDiffPanel`). The panel
    /// itself stays hidden until toggled for a tab.
    #[dynamic(default = "default_true")]
    pub enabled: bool,

    /// Which side of the terminal area the panel docks to.
    #[dynamic(default)]
    pub position: DiffPanelPosition,

    /// The mode a newly opened panel starts in; its header button switches.
    #[dynamic(default)]
    pub default_mode: DiffPanelMode,

    /// Initial panel width in pixels, calibrated for a 2x (Retina) display;
    /// scales with display density like `sidebar_width_px`. A drag-resize
    /// overrides it and is remembered across restarts.
    #[dynamic(default = "default_diff_panel_width_px")]
    pub width_px: usize,

    /// Behaviour of a panel dragged shorter than the pane.
    #[dynamic(default)]
    pub raised_mode: DiffPanelRaisedMode,

    /// How close (in pixels at 2x) the dragged bottom edge must come to the
    /// bottom, or to the docked input strip, to snap onto it.
    #[dynamic(default = "default_diff_panel_snap_px")]
    pub snap_px: usize,

    /// Keep a raised panel above the active pane's input. As a prompt grows
    /// (an agent's input box, from the cursor up to the rule that opens it)
    /// the panel's bottom edge rises to stay one row clear of it, and drops
    /// back to the dragged height as the prompt shrinks. Off by default: the
    /// panel then stays exactly where it was dragged.
    #[dynamic(default)]
    pub avoid_input: bool,

    /// What a diff line wider than the panel does: `"Wrap"` (continue on
    /// the next rows), `"Scroll"` (scroll sideways) or `"Clip"`.
    #[dynamic(default)]
    pub long_lines: DiffPanelLongLines,

    /// How often the visible panel re-reads the working copy, in
    /// milliseconds.
    #[dynamic(default = "default_diff_panel_refresh_ms")]
    pub refresh_ms: u64,

    /// Files larger than this are listed but not diffed.
    #[dynamic(default = "default_diff_panel_max_file_bytes")]
    pub max_file_bytes: usize,

    /// Upper bound on files recorded in a snapshot baseline, used when the
    /// directory is under neither Git nor Subversion.
    #[dynamic(default = "default_diff_panel_snapshot_max_files")]
    pub snapshot_max_files: usize,

    /// How many directory levels below the pane's directory to look for Git
    /// and Subversion working copies when the directory itself is in none —
    /// a flat workspace with one checkout per module. `0` turns the search off.
    #[dynamic(default = "default_diff_panel_nested_max_depth")]
    pub nested_max_depth: usize,

    /// Most working copies collected by that search; the rest are left out
    /// and the panel says so.
    #[dynamic(default = "default_diff_panel_nested_max_roots")]
    pub nested_max_roots: usize,

    /// Git repositories (their top-level directories; `~` allowed) whose
    /// own `.git/config` may run commands when the panel reads them: an
    /// fsmonitor hook, `textconv` diff drivers and `clean`/`smudge`/`process`
    /// filters, as git-crypt and `git lfs install --local` set up. In any
    /// other repository the panel switches those off, since the panel runs
    /// Git on its own in any directory a pane visits, a downloaded one
    /// included. Commands from the global and system Git config always run.
    #[dynamic(default)]
    pub trusted_repos: Vec<String>,
}

impl Default for DiffPanelConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            position: DiffPanelPosition::default(),
            default_mode: DiffPanelMode::default(),
            width_px: default_diff_panel_width_px(),
            raised_mode: DiffPanelRaisedMode::default(),
            snap_px: default_diff_panel_snap_px(),
            avoid_input: false,
            long_lines: DiffPanelLongLines::default(),
            refresh_ms: default_diff_panel_refresh_ms(),
            max_file_bytes: default_diff_panel_max_file_bytes(),
            snapshot_max_files: default_diff_panel_snapshot_max_files(),
            nested_max_depth: default_diff_panel_nested_max_depth(),
            nested_max_roots: default_diff_panel_nested_max_roots(),
            trusted_repos: Vec::new(),
        }
    }
}

/// What the sidebar search field finds besides the tab list
/// (`sidebar_search`). Each kind can be left out.
///
/// ```lua
/// config.sidebar_search = { scrollback = false }
/// ```
#[derive(Debug, Clone, PartialEq, FromDynamic, ToDynamic)]
pub struct SidebarSearchConfig {
    /// Commands of the palette, pane layouts and ssh hosts (`>`).
    #[dynamic(default = "default_true")]
    pub commands: bool,
    /// Files of the active pane's project, by name (`/`). Read on a worker,
    /// from `git ls-files` or a walk of the folder.
    #[dynamic(default = "default_true")]
    pub files: bool,
    /// Past agent sessions, by title, first prompt and folder (`@`).
    #[dynamic(default = "default_true")]
    pub sessions: bool,
    /// Text in the scrollback of this window's panes (`#`), searched in
    /// memory when asked. Nothing is indexed or written anywhere; previews
    /// pass through `secret_masking`.
    #[dynamic(default = "default_true")]
    pub scrollback: bool,
}

impl Default for SidebarSearchConfig {
    fn default() -> Self {
        Self {
            commands: true,
            files: true,
            sessions: true,
            scrollback: true,
        }
    }
}

#[derive(Debug, Clone, FromDynamic, ToDynamic)]
pub struct RichInputConfig {
    /// Enable the optional multiline input composer overlay.
    #[dynamic(default)]
    pub enabled: bool,

    /// Only open the composer when the active pane is a detected agent pane.
    #[dynamic(default = "default_true")]
    pub agent_panes_only: bool,

    /// Render a persistent multiline input strip docked at the bottom of the
    /// active pane (Warp-style) instead of only the on-demand overlay modal.
    /// The docked strip reserves rows from the terminal viewport and is always
    /// visible while `enabled`; it is not subject to `agent_panes_only`.
    #[dynamic(default)]
    pub docked: bool,

    /// Maximum number of visible content rows for the docked input strip. The
    /// strip grows with typed content up to this many rows, then scrolls
    /// internally. Clamped to a sane range at render time.
    #[dynamic(default = "default_rich_input_dock_rows")]
    pub dock_rows: usize,

    /// Show a character/line summary of what will be sent.
    #[dynamic(default = "default_true")]
    pub show_send_preview: bool,

    /// Require a second submit press to send multiline content.
    #[dynamic(default)]
    pub require_confirm_for_multiline: bool,

    /// Maximum number of previous submissions kept for history recall.
    #[dynamic(default = "default_rich_input_history_limit")]
    pub history_limit: usize,
}

impl Default for RichInputConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            agent_panes_only: true,
            show_send_preview: true,
            require_confirm_for_multiline: false,
            history_limit: default_rich_input_history_limit(),
            docked: false,
            dock_rows: default_rich_input_dock_rows(),
        }
    }
}

/// Experimental "assist" features (TGZTerminal): shell integration injection,
/// command-block marks and navigation, the Ask panel and the MCP reverse
/// channel. Every switch defaults to off.
#[derive(Debug, Clone, FromDynamic, ToDynamic)]
pub struct AssistConfig {
    /// Inject OSC 133 shell integration into zsh shells the local domain
    /// spawns as the default program (via a temporary `ZDOTDIR`). Without
    /// it, command blocks fall back to guessing prompts and there are no
    /// exit codes.
    #[dynamic(default)]
    pub shell_integration: bool,

    /// Failed-command marks, CMD+Up/Down between prompts and
    /// CMD+Shift+C to copy the last command's output.
    #[dynamic(default)]
    pub command_blocks: bool,

    /// The Ask panel (CMD+I).
    #[dynamic(default)]
    pub ask: AssistAskConfig,

    /// User-defined answer providers, merged over the built-ins (`claude`,
    /// `codex`). A provider with a built-in's name replaces it.
    #[dynamic(default)]
    pub providers: BTreeMap<String, AssistProviderConfig>,

    /// Label suggested commands "Only looks" / "Changes files" / "Deletes",
    /// and ask again before running anything that deletes.
    #[dynamic(default = "default_true")]
    pub risk_labels: bool,

    /// `wezterm cli mcp`: lets agents in panes read command blocks.
    #[dynamic(default)]
    pub mcp: AssistMcpConfig,
}

impl Default for AssistConfig {
    fn default() -> Self {
        Self {
            shell_integration: false,
            command_blocks: false,
            ask: AssistAskConfig::default(),
            providers: BTreeMap::new(),
            risk_labels: true,
            mcp: AssistMcpConfig::default(),
        }
    }
}

/// What the answering CLI may do while it answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, FromDynamic, ToDynamic)]
pub enum AssistTools {
    /// Read, Grep and Glob inside the pane's directory (local panes only).
    #[default]
    ReadOnly,
    /// No tools: the CLI sees only the context we send.
    ContextOnly,
}

#[derive(Debug, Clone, FromDynamic, ToDynamic)]
pub struct AssistAskConfig {
    #[dynamic(default)]
    pub enabled: bool,

    /// Key into `assist.providers` / the built-ins.
    #[dynamic(default = "default_assist_provider")]
    pub provider: String,

    /// Model override passed to the provider when it supports one.
    #[dynamic(default)]
    pub model: Option<String>,

    /// Reasoning effort for an ordinary question.
    #[dynamic(default = "default_assist_effort")]
    pub effort: String,

    /// Reasoning effort for "think longer" (Alt+Enter).
    #[dynamic(default = "default_assist_think_effort")]
    pub think_effort: String,

    /// How many recent command blocks are sent as context.
    #[dynamic(default = "default_assist_context_blocks")]
    pub context_blocks: usize,

    /// Upper bound on the context sent, in bytes; oldest output goes first.
    #[dynamic(default = "default_assist_max_context_bytes")]
    pub max_context_bytes: usize,

    /// A request still running after this long is stopped.
    #[dynamic(default = "default_assist_timeout_secs")]
    pub timeout_secs: u64,

    #[dynamic(default)]
    pub tools: AssistTools,

    /// Read-permission deny patterns handed to the provider on top of the
    /// secret masking applied to everything we send.
    #[dynamic(default = "default_assist_deny_read")]
    pub deny_read: Vec<String>,
}

impl Default for AssistAskConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            provider: default_assist_provider(),
            model: None,
            effort: default_assist_effort(),
            think_effort: default_assist_think_effort(),
            context_blocks: default_assist_context_blocks(),
            max_context_bytes: default_assist_max_context_bytes(),
            timeout_secs: default_assist_timeout_secs(),
            tools: AssistTools::default(),
            deny_read: default_assist_deny_read(),
        }
    }
}

/// How a provider's stdout is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, FromDynamic, ToDynamic)]
pub enum AssistStreamFormat {
    /// `claude -p --output-format stream-json` events, one JSON per line.
    ClaudeStreamJson,
    /// Plain text, shown as it arrives.
    #[default]
    Text,
}

/// A user-defined answer provider. The prompt is written to its stdin.
#[derive(Debug, Clone, Default, FromDynamic, ToDynamic)]
pub struct AssistProviderConfig {
    /// Full command line, program first.
    pub argv: Vec<String>,
    #[dynamic(default)]
    pub stream: AssistStreamFormat,
}

#[derive(Debug, Clone, Default, FromDynamic, ToDynamic)]
pub struct AssistMcpConfig {
    /// Answer `GetCommandBlocks` requests (and so `wezterm cli get-blocks`
    /// and the MCP tools built on it).
    #[dynamic(default)]
    pub enabled: bool,
    /// Offer the `terminal_insert_command` MCP tool. It pastes a command at
    /// a pane's prompt and never presses Enter.
    #[dynamic(default)]
    pub allow_insert: bool,
}

fn default_assist_provider() -> String {
    "claude".to_string()
}

fn default_assist_effort() -> String {
    "low".to_string()
}

fn default_assist_think_effort() -> String {
    "high".to_string()
}

fn default_assist_context_blocks() -> usize {
    3
}

fn default_assist_max_context_bytes() -> usize {
    24_000
}

fn default_assist_timeout_secs() -> u64 {
    120
}

fn default_assist_deny_read() -> Vec<String> {
    [
        "**/.env*",
        "~/.ssh/**",
        "~/.aws/**",
        "~/.gnupg/**",
        "**/*.pem",
        "**/*.key",
        "**/id_rsa*",
        "**/id_ed25519*",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, FromDynamic, ToDynamic)]
pub enum AgentTelemetryField {
    Kind,
    Model,
    Status,
    InputTokens,
    OutputTokens,
    TotalTokens,
    EstimatedCost,
}

#[derive(Debug, Clone, FromDynamic, ToDynamic)]
pub struct AgentTelemetryConfig {
    /// Enable vendor-neutral agent telemetry display surfaces.
    #[dynamic(default)]
    pub enabled: bool,

    /// Fields accepted by the telemetry UI and status surfaces.
    #[dynamic(default = "default_agent_telemetry_fields")]
    pub fields: Vec<AgentTelemetryField>,
}

impl Default for AgentTelemetryConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            fields: default_agent_telemetry_fields(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, FromDynamic, ToDynamic)]
pub enum PaneToolbeltPosition {
    Top,
    Bottom,
}

impl Default for PaneToolbeltPosition {
    fn default() -> Self {
        Self::Top
    }
}

/// Colour pair used by the sidebar's working-agent throbber ring and the
/// active-tab rail gradient.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromDynamic, ToDynamic)]
pub enum AgentRingColors {
    RedBlue,
    OrangeCyan,
    TanSage,
    BrownSlate,
    /// This build's brand pair: `BRAND_ATTENTION` warm, `BRAND_ACCENT` cool.
    /// Falls back to the accent default when the build carries no palette.
    Brand,
}

impl Default for AgentRingColors {
    fn default() -> Self {
        if crate::brand::has_palette() {
            Self::Brand
        } else {
            Self::RedBlue
        }
    }
}

impl AgentRingColors {
    /// The warm end alone, for a partially configured brand pair.
    pub fn warm_stop(self) -> (u8, u8, u8) {
        self.stops().0
    }

    /// The two sRGB stops of the pair, warm end first.
    pub fn stops(self) -> ((u8, u8, u8), (u8, u8, u8)) {
        match self {
            Self::RedBlue => ((0xff, 0x6b, 0x6b), (0x58, 0xa6, 0xff)),
            Self::OrangeCyan => ((0xff, 0x8a, 0x3d), (0x35, 0xd6, 0xd6)),
            Self::TanSage => ((0xa9, 0x7f, 0x5c), (0x7d, 0x90, 0x60)),
            Self::BrownSlate => ((0x6e, 0x61, 0x47), (0x4a, 0x64, 0x70)),
            // An unset BRAND_ATTENTION keeps the default warm stop, so a brand
            // that names only an accent still gets a coherent pair.
            Self::Brand => (
                match crate::brand::ATTENTION {
                    Some(c) => c,
                    None => Self::RedBlue.warm_stop(),
                },
                crate::brand::accent(),
            ),
        }
    }

    /// Settled-ring stop: the cool end at 55% brightness, scaled in sRGB bytes
    /// exactly as the design mockup's `applyVars()` does.
    pub fn settled_stop(self) -> (u8, u8, u8) {
        let (_, (r, g, b)) = self.stops();
        (dim_srgb(r), dim_srgb(g), dim_srgb(b))
    }
}

/// The 55% scaling that turns a ring's cool end into its settled hairline.
/// Exposed so a `ring_b` override can be dimmed by exactly the same rule the
/// presets are.
pub fn dim_srgb(channel: u8) -> u8 {
    (channel as f32 * 0.55).round() as u8
}

/// Per-animation colour overrides for the sidebar.
///
/// Every entry is optional and falls back to the `agent_ui.ring_colors` preset;
/// an unset `resolve` keeps the derived cool-end-at-55% hairline rather than
/// becoming the full-strength cool end.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, FromDynamic, ToDynamic)]
pub struct AgentAnimationColors {
    /// Warm ring stop: the throbber's first arc, and the default source for
    /// the waiting glow and the working dot pulse.
    #[dynamic(default)]
    pub ring_a: Option<RgbaColor>,

    /// Cool ring stop: the throbber's second arc and the far end of the rail
    /// gradient.
    #[dynamic(default)]
    pub ring_b: Option<RgbaColor>,

    /// Resolve ripple and the hairline it settles into.
    #[dynamic(default)]
    pub resolve: Option<RgbaColor>,

    /// Standing outline on a row whose agent is blocked on the user.
    #[dynamic(default)]
    pub waiting_glow: Option<RgbaColor>,

    /// Colour a working agent's status dot breathes in.
    #[dynamic(default)]
    pub dot_pulse: Option<RgbaColor>,
}

/// Sidebar motion switches.
///
/// `enabled` is the master switch for every animated element. The waiting glow
/// is deliberately *not* under it: it is static state (this agent is blocked on
/// you) drawn with no phase and no scheduled frame, so switching motion off
/// must not also throw away the only mark saying which agent still needs you.
/// It has its own `waiting_glow` toggle for users who want it gone.
#[derive(Debug, Clone, FromDynamic, ToDynamic)]
pub struct AgentAnimationsConfig {
    /// Master switch for all sidebar motion. See the struct comment for why
    /// the (static) waiting glow survives it.
    #[dynamic(default = "default_true")]
    pub enabled: bool,

    /// Keep animating while the window is not focused. Off restores upstream's
    /// focus-gated frame scheduling, so throbbers freeze in the background.
    #[dynamic(default = "default_true")]
    pub unfocused: bool,

    /// Rotating two-tone throbber around a working agent's tab row.
    #[dynamic(default = "default_true")]
    pub working_ring: bool,

    /// One-shot swell-and-fade when an agent finishes, plus the faint hairline
    /// it leaves behind.
    #[dynamic(default = "default_true")]
    pub resolve_ripple: bool,

    /// Standing outline marking an agent that needs input. Static, but listed
    /// here so it can be turned off.
    #[dynamic(default = "default_true")]
    pub waiting_glow: bool,

    /// Slide-in played when a new agent row appears.
    #[dynamic(default = "default_true")]
    pub agent_enter: bool,

    /// Opacity drift of the active tab's gradient rail. Off by default: it
    /// moves without saying anything the ring does not.
    #[dynamic(default)]
    pub rail_breathe: bool,

    /// Brightness pulse of a working agent's status dot. Additionally gated by
    /// the older `agent_ui.pulse_working_dot`. Off by default, for the same
    /// reason as `rail_breathe`.
    #[dynamic(default)]
    pub dot_pulse: bool,

    /// Hold every animation still while the system asks for reduced motion
    /// (macOS: Accessibility › Display › Reduce motion). A working agent's
    /// ring then stands as a full ring in the running colour.
    #[dynamic(default = "default_true")]
    pub follow_reduce_motion: bool,

    /// Per-animation colour overrides.
    #[dynamic(default)]
    pub colors: AgentAnimationColors,
}

impl Default for AgentAnimationsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            unfocused: true,
            working_ring: true,
            resolve_ripple: true,
            waiting_glow: true,
            agent_enter: true,
            rail_breathe: false,
            dot_pulse: false,
            follow_reduce_motion: true,
            colors: AgentAnimationColors::default(),
        }
    }
}

#[derive(Debug, Clone, FromDynamic, ToDynamic)]
pub struct AgentAdapterConfig {
    /// Enable passive detection for this adapter.
    #[dynamic(default = "default_true")]
    pub enabled: bool,

    /// Human-readable label shown in agent UI.
    pub label: Option<String>,

    /// Compact label used in narrow sidebar tabs.
    pub short_label: Option<String>,

    /// Optional adapter accent color, as a CSS-style color string.
    pub color: Option<String>,

    /// Additional foreground process basenames that identify this adapter.
    #[dynamic(default)]
    pub process_names: Vec<String>,

    /// Additional lowercase title fragments that identify this adapter.
    #[dynamic(default)]
    pub title_patterns: Vec<String>,

    /// Visible text fragments that identify this adapter.
    ///
    /// Use phrases, not bare brand words: a single token like `amp` or `cursor`
    /// appears in ordinary output (man pages, source, package names) and made
    /// plain shells detect as agents. Brand tokens belong in `title_patterns`,
    /// where the haystack is one short string rather than a whole screen.
    #[dynamic(default)]
    pub visible_patterns: Vec<String>,

    /// Visible text fragments printed only while this adapter is actively
    /// working. Drive the Running status, and count as identity evidence when no
    /// other enabled adapter claims the same fragment.
    #[dynamic(default)]
    pub running_patterns: Vec<String>,

    /// Visible text fragments printed only while this adapter sits idle at its
    /// own prompt. Drive the `WaitingForInput` status, and therefore the waiting
    /// queue, the row glow and the dock badge.
    ///
    /// Never identity evidence: a prompt glyph is not a brand, and treating one
    /// as identity would badge every plain shell. Consulted only after the
    /// running checks have already declined, so a busy agent is never read as
    /// waiting. Leave empty to fall back to the built-in generic prompt-glyph
    /// scan, which is what every adapter relied on before this field existed.
    #[dynamic(default)]
    pub waiting_patterns: Vec<String>,

    /// Treat a pane running this adapter as waiting for input whenever no
    /// running or waiting evidence is on screen.
    ///
    /// For adapters whose idle prompt is a featureless input box (no prompt
    /// glyph, no placeholder), the idle screen carries no text a pattern could
    /// match, so the pane would otherwise decay to `Unknown` and never join the
    /// waiting queue. Only honoured when the pane's identity is strong (process
    /// or title match): visible-text identity alone can badge a pane that is
    /// merely *displaying* adapter-related text, and a plain shell must never
    /// read as waiting.
    #[dynamic(default)]
    pub waiting_when_quiet: bool,

    /// Visible text fragments belonging to this adapter's own TUI furniture —
    /// its footer, hint line or status bar. Identity evidence only, never
    /// status: they are on screen whether or not the agent is busy.
    #[dynamic(default)]
    pub chrome_patterns: Vec<String>,

    /// Transcript chrome fragments removed from copy actions.
    ///
    /// Never used for identity: these are deliberately short and generic
    /// (`tokens`, `ctx:`), which is exactly what must not badge a pane.
    #[dynamic(default)]
    pub strip_patterns: Vec<String>,

    /// Visible text fragments that identify a model name.
    #[dynamic(default)]
    pub model_patterns: Vec<String>,

    /// Command argv template used to resume a known agent session.
    #[dynamic(default)]
    pub resume_command: Option<Vec<String>>,

    /// Command argv template used to resume the latest agent session.
    #[dynamic(default)]
    pub resume_latest_command: Option<Vec<String>>,

    /// Command argv template used to attach to an agent session.
    #[dynamic(default)]
    pub attach_command: Option<Vec<String>>,

    /// Local path templates opened by the Details toolbelt action.
    #[dynamic(default)]
    pub detail_paths: Option<Vec<String>>,

    /// Command argv used by the sidebar launcher to start a fresh session.
    /// Unlike the resume/attach templates this takes no substitutions: the
    /// working directory is supplied by the launcher, not baked into argv.
    #[dynamic(default)]
    pub launch_command: Option<Vec<String>>,

    /// Domain this adapter launches into, overriding
    /// `agent_ui.launcher.domain`. Useful when one agent lives in WSL and
    /// another on the Windows host.
    #[dynamic(default)]
    pub launch_domain: Option<String>,

    /// Tab title given to panes this adapter launches, instead of the derived
    /// `"Claude agent"`-style label.
    ///
    /// On Windows this matters most for adapters launched inside WSL: the
    /// pane's foreground process is the `wslhost.exe` shim there, so without a
    /// spawn-time title the tab can only be named after the shim or the
    /// adapter's own OSC titles.
    #[dynamic(default)]
    pub tab_title: Option<String>,
}

impl Default for AgentAdapterConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            label: None,
            short_label: None,
            color: None,
            process_names: Vec::new(),
            title_patterns: Vec::new(),
            visible_patterns: Vec::new(),
            running_patterns: Vec::new(),
            waiting_patterns: Vec::new(),
            waiting_when_quiet: false,
            chrome_patterns: Vec::new(),
            strip_patterns: Vec::new(),
            model_patterns: Vec::new(),
            resume_command: None,
            resume_latest_command: None,
            attach_command: None,
            detail_paths: None,
            launch_command: None,
            launch_domain: None,
            tab_title: None,
        }
    }
}

impl AgentAdapterConfig {
    fn with_defaults(
        label: &str,
        short_label: &str,
        color: &str,
        process_names: &[&str],
        title_patterns: &[&str],
        visible_patterns: &[&str],
        strip_patterns: &[&str],
        model_patterns: &[&str],
    ) -> Self {
        Self {
            enabled: true,
            label: Some(label.to_string()),
            short_label: Some(short_label.to_string()),
            color: Some(color.to_string()),
            process_names: process_names.iter().map(|name| name.to_string()).collect(),
            title_patterns: title_patterns
                .iter()
                .map(|pattern| pattern.to_string())
                .collect(),
            visible_patterns: visible_patterns
                .iter()
                .map(|pattern| pattern.to_string())
                .collect(),
            running_patterns: Vec::new(),
            waiting_patterns: Vec::new(),
            waiting_when_quiet: false,
            chrome_patterns: Vec::new(),
            strip_patterns: strip_patterns
                .iter()
                .map(|pattern| pattern.to_string())
                .collect(),
            model_patterns: model_patterns
                .iter()
                .map(|pattern| pattern.to_string())
                .collect(),
            resume_command: None,
            resume_latest_command: None,
            attach_command: None,
            detail_paths: None,
            launch_command: None,
            launch_domain: None,
            tab_title: None,
        }
    }

    /// Set the launcher argv from a single command name. Built-in adapters all
    /// launch a bare CLI with no arguments; the launcher supplies the cwd.
    fn with_launch(mut self, command: &str) -> Self {
        self.launch_command = Some(vec![command.to_string()]);
        self
    }

    /// Set the visible-text markers this adapter is recognized by: `running`
    /// prints only while it works, `chrome` is its permanent TUI furniture.
    fn with_markers(mut self, running: &[&str], chrome: &[&str]) -> Self {
        self.running_patterns = running.iter().map(|p| p.to_string()).collect();
        self.chrome_patterns = chrome.iter().map(|p| p.to_string()).collect();
        self
    }

    /// Set the visible-text fragments that mean this adapter is idle at its own
    /// prompt. Separate from `with_markers` because most adapters have no
    /// distinctive prompt and are better served by the generic glyph scan.
    fn with_waiting(mut self, waiting: &[&str]) -> Self {
        self.waiting_patterns = waiting.iter().map(|p| p.to_string()).collect();
        self
    }
}

pub type AgentAdaptersConfig = BTreeMap<String, AgentAdapterConfig>;

pub fn default_agent_adapters() -> AgentAdaptersConfig {
    let mut adapters = AgentAdaptersConfig::new();
    let mut claude = AgentAdapterConfig::with_defaults(
        "Claude",
        "Cl",
        "#db7a52",
        &["claude", "claude-code", "claude_code"],
        &["claude code", "claude"],
        &["claude code", "claude team", "welcome to claude"],
        &[
            "sessionstart:startup",
            "auto mode",
            "shift+tab",
            "for agents",
            "token usage",
            "tokens used",
            "tokens remaining",
            "ctx:",
            "% used",
            "% left",
            "tokens",
            "expires",
            "reset usage",
            "reset limit",
            "cooked for",
            "brewed for",
            "claude code",
            "welcome to claude",
            "model:",
            "cwd:",
            "working directory:",
            "tips:",
            "tip:",
            "fable 5 is back",
        ],
        &["sonnet", "opus", "haiku"],
    );
    claude.resume_command = Some(vec![
        "claude".to_string(),
        "--resume".to_string(),
        "{session_id}".to_string(),
    ]);
    claude.resume_latest_command = Some(vec!["claude".to_string(), "--resume".to_string()]);
    claude.detail_paths = Some(vec![
        "{home}/.claude/projects/{claude_project_path}".to_string()
    ]);
    claude.launch_command = Some(vec!["claude".to_string()]);
    // Claude Code usually runs as `node` and titles its pane with the current
    // task, so its own footer is the only durable identity signal once the
    // startup banner scrolls away.
    claude.running_patterns = vec!["esc to interrupt".to_string()];
    claude.chrome_patterns = [
        "? for shortcuts",
        "/help for help",
        "auto mode on (shift+tab",
        "shift+tab to cycle",
        "bypass permissions on",
        "plan mode on",
        "accept edits on",
        "context left until auto-compact",
        r"re:\bctx:\s*\d+%",
        r"re:\d+%\s+context\s+left",
    ]
    .iter()
    .map(|p| p.to_string())
    .collect();
    adapters.insert("claude".to_string(), claude);

    let mut codex = AgentAdapterConfig::with_defaults(
        "Codex",
        "Cx",
        "#3da37a",
        &["codex", "openai-codex", "openai_codex"],
        &["codex"],
        &["openai codex", "codex cli", "welcome to codex"],
        &["tokens", "context", "approval", "sandbox"],
        &["gpt-5", "gpt-4"],
    );
    codex.resume_command = Some(vec![
        "codex".to_string(),
        "resume".to_string(),
        "{session_id}".to_string(),
    ]);
    codex.resume_latest_command = Some(vec![
        "codex".to_string(),
        "resume".to_string(),
        "--last".to_string(),
    ]);
    codex.detail_paths = Some(vec![
        "{home}/.codex/sessions".to_string(),
        "{home}/.codex/log".to_string(),
    ]);
    codex.launch_command = Some(vec!["codex".to_string()]);
    codex.running_patterns = vec!["esc to interrupt".to_string()];
    codex.chrome_patterns = [
        "send q or ctrl+c to exit",
        "/approvals",
        "/status for session",
    ]
    .iter()
    .map(|p| p.to_string())
    .collect();
    adapters.insert("codex".to_string(), codex);
    let mut gemini = AgentAdapterConfig::with_defaults(
        "Gemini",
        "G",
        "#4785eb",
        &["gemini", "gemini-cli", "gemini_cli"],
        &["gemini"],
        &["gemini cli", "google gemini", "welcome to gemini"],
        &["tokens", "context"],
        &["gemini"],
    )
    .with_launch("gemini")
    .with_markers(&["esc to cancel"], &["type your message", "/help for more"])
    .with_waiting(&["type your message"]);
    gemini.detail_paths = Some(vec!["{home}/.gemini".to_string()]);
    adapters.insert("gemini".to_string(), gemini);
    let mut opencode = AgentAdapterConfig::with_defaults(
        "OpenCode",
        "Oc",
        "#38a8b3",
        &["opencode", "open-code", "open_code"],
        &["opencode", "open code"],
        &["opencode", "open code"],
        &["tokens", "context"],
        &["sonnet", "opus", "gpt", "gemini"],
    );
    opencode.resume_command = Some(vec![
        "opencode".to_string(),
        "-s".to_string(),
        "{session_id}".to_string(),
    ]);
    opencode.resume_latest_command = Some(vec!["opencode".to_string(), "-c".to_string()]);
    opencode.attach_command = Some(vec![
        "opencode".to_string(),
        "attach".to_string(),
        "{attach_url}".to_string(),
    ]);
    opencode.detail_paths = Some(vec![
        "{home}/.local/share/opencode/log".to_string(),
        "{home}/.local/share/opencode/storage".to_string(),
    ]);
    opencode.launch_command = Some(vec!["opencode".to_string()]);
    // OpenCode 1.18's busy footer renders `Working...` (its `busyText`
    // default); the older `esc to interrupt` footer is kept for older builds.
    opencode.running_patterns = vec!["esc to interrupt".to_string(), "working...".to_string()];
    // A permission dialog is the one in-session waiting state opencode renders
    // as text; the plain idle prompt is a featureless input box, which is why
    // `waiting_when_quiet` covers the rest.
    opencode.waiting_patterns = vec!["permission required".to_string()];
    opencode.waiting_when_quiet = true;
    opencode.chrome_patterns = vec!["opencode v".to_string()];
    adapters.insert("opencode".to_string(), opencode);

    let mut copilot = AgentAdapterConfig::with_defaults(
        "Copilot",
        "Cp",
        "#57a85f",
        &[
            "copilot",
            "copilot-cli",
            "gh-copilot",
            "github-copilot",
            "github-copilot-cli",
        ],
        &["copilot", "copilot cli", "github copilot"],
        &[
            "github copilot",
            "github copilot cli",
            "copilot cli",
            "gh copilot",
        ],
        &["tokens", "context"],
        &["gpt", "claude"],
    );
    copilot.resume_command = Some(vec![
        "copilot".to_string(),
        "--resume={session_id}".to_string(),
    ]);
    copilot.resume_latest_command = Some(vec!["copilot".to_string(), "--continue".to_string()]);
    copilot.detail_paths = Some(vec![
        "{home}/.copilot/session-state/{session_id}".to_string(),
        "{home}/.copilot/session-state".to_string(),
    ]);
    copilot.launch_command = Some(vec!["copilot".to_string()]);
    copilot.running_patterns = vec![
        "esc to interrupt".to_string(),
        "esc to stop".to_string(),
        "ctrl+c to interrupt".to_string(),
    ];
    adapters.insert("copilot".to_string(), copilot);

    let mut antigravity = AgentAdapterConfig::with_defaults(
        "Antigravity",
        "Ag",
        "#9b7cff",
        &["antigravity", "antigravity-cli", "agy"],
        &["antigravity", "antigravity cli", "agy"],
        &[
            "antigravity cli",
            "antigravity agent",
            "welcome to antigravity",
        ],
        &["tokens", "context", "approval", "sandbox"],
        &["gemini", "claude", "gpt"],
    );
    antigravity.launch_command = Some(vec!["antigravity".to_string()]);
    // agy's processing footer is `esc to cancel` (not `interrupt`), and its
    // braille spinner line reads `⣽ Working...`.
    antigravity.running_patterns = vec![
        "esc to interrupt".to_string(),
        "esc to stop".to_string(),
        "ctrl+c to interrupt".to_string(),
        "esc to cancel".to_string(),
        "esc to interrupt generation.".to_string(),
    ];
    // agy's idle footer is `? for shortcuts`; while processing the footer
    // flips to `esc to cancel`, so this never fires on a busy agent.
    antigravity.waiting_patterns = vec!["? for shortcuts".to_string()];
    antigravity.chrome_patterns = vec![
        "antigravity cli".to_string(),
        "antigravity agent".to_string(),
    ];
    antigravity.detail_paths = Some(vec![
        "{home}/.gemini/antigravity-cli/brain/{session_id}/.system_generated/logs".to_string(),
        "{home}/.gemini/antigravity-cli".to_string(),
    ]);
    adapters.insert("antigravity".to_string(), antigravity);
    adapters.insert(
        "cursor".to_string(),
        AgentAdapterConfig::with_defaults(
            "Cursor",
            "Cu",
            "#706bd1",
            &["cursor"],
            &["cursor"],
            &["cursor agent", "cursor-agent", "cursor cli"],
            &["tokens", "context"],
            &["gpt", "claude"],
        )
        // The Cursor terminal agent ships as `cursor-agent`; plain `cursor`
        // is the GUI editor launcher and would not start an agent session.
        .with_launch("cursor-agent")
        .with_markers(&["esc to interrupt"], &[]),
    );
    adapters.insert(
        "amp".to_string(),
        AgentAdapterConfig::with_defaults(
            "Amp",
            "A",
            "#bd5cad",
            &["amp"],
            &["amp"],
            &["amp cli", "sourcegraph amp", "amp v"],
            &["tokens", "context"],
            &["sonnet", "opus"],
        )
        .with_launch("amp")
        .with_markers(&["esc to interrupt"], &[]),
    );
    adapters
}

/// Working directory rule used when the sidebar launcher starts an agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromDynamic, ToDynamic)]
pub enum AgentLauncherCwd {
    /// Use the active pane's current working directory verbatim.
    ActivePane,
    /// Walk up from the active pane's directory to the nearest project root.
    ProjectRoot,
}

impl Default for AgentLauncherCwd {
    fn default() -> Self {
        Self::ActivePane
    }
}

/// Where the sidebar launcher puts a freshly started agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromDynamic, ToDynamic)]
pub enum AgentLaunchTarget {
    /// Open the agent in a new tab.
    NewTab,
    /// Split the active pane and put the agent beside it.
    SplitPane,
    /// Split in, then zoom the agent pane so it fills the tab. Un-zooming
    /// (`SetPaneZoomState(false)`) restores the panes that were there before.
    Zoomed,
}

impl Default for AgentLaunchTarget {
    fn default() -> Self {
        Self::SplitPane
    }
}

/// How the launcher picks a split target for the second and later agent
/// launched into the same tab. Only consulted when the resolved launch
/// target is `SplitPane` or `Zoomed`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromDynamic, ToDynamic)]
pub enum AgentTilePolicy {
    /// Split the largest eligible pane along its longer axis, so repeated
    /// launches tile into an even-ish grid instead of repeatedly halving
    /// whichever pane happens to be active.
    SplitLargest,
    /// Always split whatever pane is currently active, the original
    /// behavior from before repeat-click tiling existed.
    ActivePane,
}

impl Default for AgentTilePolicy {
    fn default() -> Self {
        Self::SplitLargest
    }
}

/// What the launcher does when the active pane is an SSH/remote session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromDynamic, ToDynamic)]
pub enum AgentRemoteBehavior {
    /// Always run the agent on this machine, in the newest local pane's
    /// directory. The agent CLI and its credentials normally live here, not on
    /// the box you happen to be shelled into.
    ForceLocal,
    /// Launch into the active pane's domain, so an SSH pane starts the agent on
    /// the remote host.
    FollowPane,
}

impl Default for AgentRemoteBehavior {
    fn default() -> Self {
        Self::ForceLocal
    }
}

/// Split orientation used when `AgentLaunchTarget::SplitPane` is in effect.
/// Mirrors `mux::tab::SplitDirection`, which the `config` crate cannot name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromDynamic, ToDynamic)]
pub enum AgentSplitDirection {
    /// Side by side.
    Horizontal,
    /// Stacked.
    Vertical,
}

impl Default for AgentSplitDirection {
    fn default() -> Self {
        Self::Horizontal
    }
}

pub fn default_agent_split_size_percent() -> u8 {
    50
}

pub fn default_max_panes_per_tab() -> u8 {
    4
}

pub fn default_project_markers() -> Vec<String> {
    vec![
        ".git".to_string(),
        ".hg".to_string(),
        ".svn".to_string(),
        ".jj".to_string(),
    ]
}

#[derive(Debug, Clone, FromDynamic, ToDynamic)]
pub struct AgentLauncherConfig {
    /// Show the sidebar agent launch button.
    #[dynamic(default = "default_true")]
    pub enabled: bool,

    /// Adapter id launched by a plain click. Defaults to Claude Code; when the
    /// named adapter is not installed, the first enabled adapter whose launch
    /// command is found on PATH is used. Set to `nil`/`""` for pure
    /// first-installed-wins behaviour.
    #[dynamic(default = "default_launcher_adapter")]
    pub default_adapter: Option<String>,

    /// Initial working directory rule. The sidebar toggle persists a runtime
    /// override that takes precedence once the user changes it.
    #[dynamic(default)]
    pub cwd: AgentLauncherCwd,

    /// Where a launched agent lands. Defaults to a split so the agent sits
    /// beside the shell it was started from; holding Alt while clicking the
    /// launcher picks the other target for that one launch.
    #[dynamic(default)]
    pub open_in: AgentLaunchTarget,

    /// Orientation for `open_in = "SplitPane"`.
    #[dynamic(default)]
    pub split_direction: AgentSplitDirection,

    /// Percentage of the split assigned to the agent pane. Clamped to 5..=95.
    #[dynamic(default = "default_agent_split_size_percent")]
    pub split_size_percent: u8,

    /// How the second and later agent launched into the same tab picks its
    /// split target.
    #[dynamic(default)]
    pub tile: AgentTilePolicy,

    /// Maximum number of eligible panes tiled into one tab before a launch
    /// that would otherwise split falls back to a new tab instead. `0` means
    /// unlimited.
    #[dynamic(default = "default_max_panes_per_tab")]
    pub max_panes_per_tab: u8,

    /// What to do when the active pane is a remote/SSH session. Defaults to
    /// running the agent locally regardless.
    #[dynamic(default)]
    pub remote_behavior: AgentRemoteBehavior,

    /// Directory entries that mark a project root for `ProjectRoot` mode.
    #[dynamic(default = "default_project_markers")]
    pub project_markers: Vec<String>,

    /// Exact domain name to launch agents into, for example `"WSL:Ubuntu"`.
    /// Takes precedence over `prefer_wsl`. A name that is not registered falls
    /// back to the active pane's domain rather than failing the spawn.
    #[dynamic(default)]
    pub domain: Option<String>,

    /// Pin a specific WSL distro, e.g. `"Ubuntu"`, for `prefer_wsl`, resume
    /// domain resolution and the worktree picker's WSL fallback — instead of
    /// whichever WSL domain happens to be registered first.
    #[dynamic(default)]
    pub wsl_distro: Option<String>,

    /// When no explicit domain is set, launch agents into the first registered
    /// WSL domain if there is one. Defaults to true on Windows, where agent
    /// CLIs are typically installed inside a distro rather than on the host.
    #[dynamic(default = "default_prefer_wsl")]
    pub prefer_wsl: bool,

    /// Most past sessions the launcher's "Resume session" submenu and the
    /// sessions dropdown list. `0` hides those rows entirely. Clamped to
    /// 0..=2000. This is a safety cap, not the list length: which sessions are
    /// listed is decided by `resume_menu_max_age_days`, and both dropdowns
    /// scroll once they outgrow the window.
    #[dynamic(default = "default_resume_menu_sessions")]
    pub resume_menu_sessions: u16,

    /// List every resumable session touched in the last this-many days. `0`
    /// drops the age limit, leaving `resume_menu_sessions` as the only bound.
    /// The default matches Claude Code's own transcript retention
    /// (`cleanupPeriodDays`, 30): an older transcript has usually been deleted
    /// already.
    #[dynamic(default = "default_resume_menu_max_age_days")]
    pub resume_menu_max_age_days: u16,

    /// Where a *resumed* session (an old session picked from the launcher's
    /// resume dropdown) opens. Fresh launches follow `open_in`; resumes follow
    /// this key. Defaults to `NewTab`, so a resumed session gets the whole tab
    /// to itself instead of splitting whatever pane happens to be active.
    #[dynamic(default = "default_resume_open_in")]
    pub resume_open_in: AgentLaunchTarget,

    /// How many agent sessions the launcher's "Reopen last window" button may
    /// restore in one click. `0` hides the button and skips reading the snapshot
    /// file entirely. Clamped to 0..=25: every restored session is a new tab and
    /// a new agent process, so the default is deliberately well under the cap.
    #[dynamic(default = "default_restore_last_window_sessions")]
    pub restore_last_window_sessions: u8,

    /// Also reopen plain shell panes (their domain and folder) with the last
    /// session's agents, in the same tabs and splits. Off by default: a
    /// restore then reopens agents only, as before.
    #[dynamic(default)]
    pub restore_shells: bool,

    /// "In new worktree" in each agent's launcher submenu.
    #[dynamic(default)]
    pub worktree: AgentWorktreeConfig,
}

/// Launching an agent on a branch of its own, in a new `git worktree`.
#[derive(Debug, Clone, FromDynamic, ToDynamic)]
pub struct AgentWorktreeConfig {
    /// Offer "In new worktree" in each agent's launcher submenu.
    #[dynamic(default = "default_true")]
    pub enabled: bool,
    /// Folder the worktrees go in, as seen by the shell the agent runs in
    /// (`~` allowed). Each repository gets a subfolder named after it.
    /// `nil` puts them beside the repository, in `<repo>.worktrees/`.
    #[dynamic(default)]
    pub root: Option<String>,
    /// Start of every new branch's name; a timestamp completes it.
    #[dynamic(default = "default_worktree_branch_prefix")]
    pub branch_prefix: String,
}

pub fn default_worktree_branch_prefix() -> String {
    "agent/".to_string()
}

impl Default for AgentWorktreeConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            root: None,
            branch_prefix: default_worktree_branch_prefix(),
        }
    }
}

pub fn default_prefer_wsl() -> bool {
    cfg!(windows)
}

pub fn default_resume_menu_sessions() -> u16 {
    1000
}

pub fn default_resume_menu_max_age_days() -> u16 {
    30
}

pub fn default_restore_last_window_sessions() -> u8 {
    8
}

pub fn default_resume_open_in() -> AgentLaunchTarget {
    AgentLaunchTarget::NewTab
}

/// Claude Code leads the launcher out of the box; an uninstalled default still
/// falls through to the first installed agent, so this only picks the winner
/// when several agents are present.
pub fn default_launcher_adapter() -> Option<String> {
    Some("claude".to_string())
}

impl Default for AgentLauncherConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            default_adapter: default_launcher_adapter(),
            cwd: AgentLauncherCwd::ActivePane,
            open_in: AgentLaunchTarget::default(),
            split_direction: AgentSplitDirection::default(),
            split_size_percent: default_agent_split_size_percent(),
            tile: AgentTilePolicy::default(),
            max_panes_per_tab: default_max_panes_per_tab(),
            remote_behavior: AgentRemoteBehavior::default(),
            project_markers: default_project_markers(),
            domain: None,
            wsl_distro: None,
            prefer_wsl: default_prefer_wsl(),
            resume_menu_sessions: default_resume_menu_sessions(),
            resume_menu_max_age_days: default_resume_menu_max_age_days(),
            resume_open_in: default_resume_open_in(),
            restore_last_window_sessions: default_restore_last_window_sessions(),
            restore_shells: false,
            worktree: AgentWorktreeConfig::default(),
        }
    }
}

/// Which edge of the tab the agent insight pane splits off.
///
/// Expressed as a side rather than a `SplitDirection` plus a flag because that
/// is what the choice actually is; the mux-level orientation is derived at the
/// call site.
pub fn default_agent_section_refresh_ms() -> u64 {
    500
}

/// `tgz_notifications`: which of TGZTerminal's system notifications show.
///
/// `enabled` is the master switch: off silences every notification the
/// process would show (programs' OSC 9/777 alerts, agent alerts, updates,
/// copy and status messages) and hides the dock badge. The other keys pick
/// within it. Program alerts keep upstream's `notification_handling`, agent
/// alerts `agent_ui.waiting_notification`, update notices
/// `check_for_updates`.
#[derive(Debug, Clone, FromDynamic, ToDynamic)]
pub struct TgzNotificationsConfig {
    #[dynamic(default = "default_true")]
    pub enabled: bool,
    /// "Copied …" confirmations after a copy from a pane or the sidebar.
    #[dynamic(default = "default_true")]
    pub copy: bool,
    /// Feedback and errors from the fork's own actions: agent launch, resume
    /// and control, layouts, the Worktree, sidebar buttons, the usage relay.
    #[dynamic(default = "default_true")]
    pub status: bool,
}

impl Default for TgzNotificationsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            copy: true,
            status: true,
        }
    }
}

/// Configuration for the agent section embedded in the sidebar.
#[derive(Debug, Clone, FromDynamic, ToDynamic)]
pub struct AgentSectionConfig {
    /// Whether the agent section is visible in the sidebar.
    #[dynamic(default = "default_true")]
    pub enabled: bool,

    /// How often the section re-reads agent state, in milliseconds.
    /// Clamped to 100..=10000.
    #[dynamic(default = "default_agent_section_refresh_ms")]
    pub refresh_ms: u64,

    /// Also list agent processes no human is typing into: SDK harnesses,
    /// one-shot `-p` runs, hook children. They write the same session files as
    /// an interactive agent but cannot be focused or resumed, so they are
    /// hidden by default — turn this on to see every agent process the vendor
    /// stores report.
    #[dynamic(default)]
    pub show_non_interactive: bool,

    /// Show transcript activity and subagent summaries in expanded rows.
    #[dynamic(default = "default_true")]
    pub show_activity: bool,

    /// Show pane-reported token and cost telemetry in expanded rows.
    #[dynamic(default = "default_true")]
    pub show_tokens: bool,

    /// Show subscription rate limits (Claude's and Codex's five-hour and
    /// weekly windows) in the usage popup and as a fill in its `Σ` button.
    /// Off also stops reading Claude's usage relay file.
    #[dynamic(default = "default_true")]
    pub show_quota: bool,

    /// Route Claude Code's `statusLine` through the terminal's usage relay,
    /// the only place Claude's rate limits can be read from. The relay keeps
    /// running the status line command you had, unchanged. Off puts the
    /// saved `statusLine` back in Claude's `settings.json`.
    #[dynamic(default = "default_true")]
    pub claude_usage_relay: bool,

    /// Sort attention-needing agents (blocked / waiting) to the top of the
    /// list so they are not buried under healthy rows.
    #[dynamic(default = "default_true")]
    pub sort_attention_first: bool,

    /// How long, in milliseconds, a subagent that has finished stays listed
    /// under its agent in the Agents section. A long-lived session otherwise
    /// lists every helper it ever started. `0` keeps them all.
    #[dynamic(default = "default_finished_subagents_keep_ms")]
    pub finished_subagents_keep_ms: u64,
}

impl Default for AgentSectionConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            refresh_ms: default_agent_section_refresh_ms(),
            show_non_interactive: false,
            show_activity: true,
            show_tokens: true,
            show_quota: true,
            claude_usage_relay: true,
            sort_attention_first: true,
            finished_subagents_keep_ms: default_finished_subagents_keep_ms(),
        }
    }
}

fn default_finished_subagents_keep_ms() -> u64 {
    3_600_000
}

/// Sidebar new-tab dropdown: the shells and domains offered by the chevron
/// next to the `+ New Tab` button.
#[derive(Debug, Clone, FromDynamic, ToDynamic)]
pub struct NewTabMenuConfig {
    /// Show the chevron next to the sidebar new-tab button.
    #[dynamic(default = "default_true")]
    pub enabled: bool,

    /// List registered spawnable domains (local, WSL distros, SSH, mux).
    #[dynamic(default = "default_true")]
    pub show_domains: bool,

    /// List shells discovered on this machine.
    #[dynamic(default = "default_true")]
    pub show_shells: bool,

    /// List `launch_menu` entries.
    #[dynamic(default = "default_true")]
    pub show_launch_menu: bool,
}

impl Default for NewTabMenuConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            show_domains: true,
            show_shells: true,
            show_launch_menu: true,
        }
    }
}

#[derive(Debug, Clone, FromDynamic, ToDynamic)]
pub struct AgentUiConfig {
    /// Enable passive agent detection and UI surfaces.
    #[dynamic(default = "default_true")]
    pub enabled: bool,

    /// Show compact agent markers in the sidebar.
    #[dynamic(default = "default_true")]
    pub show_sidebar_badges: bool,

    /// Show the active-pane agent toolbelt.
    #[dynamic(default = "default_true")]
    pub show_pane_toolbelt: bool,

    /// Allow agent UI actions that spawn processes or open local files.
    #[dynamic(default)]
    pub enable_control_actions: bool,

    /// Type `continue` into an agent whose turn ended on a temporary API
    /// error (overloaded, rate limited, a server error), a few times at most.
    /// Needs `enable_control_actions` too, and an agent identified by its
    /// process or a user var, never by screen text.
    #[dynamic(default)]
    pub auto_continue: bool,

    /// Show Stop in expanded herd rows when the agent can be interrupted.
    #[dynamic(default = "default_true")]
    pub show_stop: bool,

    /// Detect known agent process and title names in addition to user vars.
    #[dynamic(default = "default_true")]
    pub detect_processes: bool,

    /// Maximum **physical** rows copied by agent copy actions, counted from the
    /// bottom of the pane's buffer regardless of the current scroll position.
    /// Wrapped output costs several physical rows per logical line, which is why
    /// the previous 500 truncated real agent sessions down to their last turn.
    /// The GUI additionally clamps this to 100_000 rows per action. Lower it to
    /// limit how much output a single copy can capture.
    #[dynamic(default = "default_agent_copy_scrollback_lines")]
    pub copy_scrollback_lines: usize,

    /// Show a throttled notification when an agent appears to wait for input.
    ///
    /// Off by default: every short task ends waiting for input, so on a busy
    /// day the toast fires after nearly every turn and turns into noise.
    #[dynamic(default)]
    pub waiting_notification: bool,

    /// Placement for the active-pane toolbelt.
    #[dynamic(default)]
    pub toolbelt_position: PaneToolbeltPosition,

    /// Per-adapter passive detection switches.
    #[dynamic(default = "default_agent_adapters")]
    pub adapters: AgentAdaptersConfig,

    /// Sidebar button that starts a fresh agent session.
    #[dynamic(default)]
    pub launcher: AgentLauncherConfig,

    /// Sidebar agent section configuration.
    #[dynamic(default)]
    pub section: AgentSectionConfig,

    /// Distinct adapter-exclusive patterns that must agree before visible pane
    /// text is accepted as an agent's identity.
    ///
    /// One brand phrase is not evidence: a pane merely displaying a log, a diff
    /// or this project's own adapter table would otherwise be badged. Clamped in
    /// practice by how many patterns an adapter actually declares, so a custom
    /// adapter with a single distinctive string still matches.
    #[dynamic(default = "default_agent_visible_identity_signals")]
    pub visible_identity_signals: u8,

    /// Whether multi-signal visible-text evidence may unlock control actions.
    ///
    /// Agents whose process is a generic interpreter (Claude Code runs as
    /// `node`) and whose title is task prose can only be recognized from their
    /// on-screen chrome, so without this their Resume/Details actions can never
    /// appear. Control actions still additionally require
    /// `enable_control_actions`.
    #[dynamic(default = "default_true")]
    pub trust_visible_evidence: bool,

    /// Pulse the agent status dot while the agent is working.
    #[dynamic(default = "default_true")]
    pub pulse_working_dot: bool,

    /// Duration of one pulse cycle, in milliseconds. Clamped to 400..=6000.
    #[dynamic(default = "default_agent_pulse_period_ms")]
    pub pulse_period_ms: u64,

    /// Colour pair for the sidebar's working-agent throbber ring and the
    /// active-tab rail. One of `RedBlue`, `OrangeCyan`, `TanSage`,
    /// `BrownSlate`.
    #[dynamic(default)]
    pub ring_colors: AgentRingColors,

    /// Sidebar motion switches and per-animation colour overrides.
    ///
    /// `None` means the user never wrote the table, which is the only thing
    /// that keeps `pulse_working_dot`'s historic master-switch meaning alive —
    /// see [`AgentUiConfig::legacy_animation_kill_switch`]. Read it through
    /// [`AgentUiConfig::resolved_animations`] rather than matching on the
    /// `Option` at call sites.
    #[dynamic(default)]
    pub animations: Option<AgentAnimationsConfig>,

    /// Show a count badge on the macOS dock icon for the number of agents
    /// waiting for input while the app is unfocused. Ignored on non-macOS
    /// platforms. Default on; set false to disable.
    #[dynamic(default = "default_true")]
    pub dock_badge: bool,

    /// Track agents that finished while the window was unfocused and never got
    /// focus since ("exited behind your back"), keeping them in the waiting
    /// queue with a dimmed badge until seen. Experimental.
    #[dynamic(default = "default_true")]
    pub track_exited_unseen: bool,

    /// How long, in milliseconds, a waiting agent's pane has to stay focused
    /// before the visit counts as having seen it and its sidebar glow clears.
    /// Switching away sooner leaves it queued, so tabbing *through* a pane does
    /// not clear it. `0` acknowledges on focus. Clicking the agent's sidebar
    /// row or its notification always acknowledges immediately.
    #[dynamic(default = "default_agent_waiting_ack_ms")]
    pub waiting_ack_ms: u64,

    /// Whether a waiting agent's tab row turns from the amber "waiting" ring
    /// to a grey "ready" once you have seen it (see `waiting_ack_ms`). Set
    /// false to keep the row amber for as long as the agent waits.
    #[dynamic(default = "default_true")]
    pub waiting_settles_when_seen: bool,

    /// After this many milliseconds a waiting agent counts as seen even if you
    /// never visited it: its row turns grey and it leaves the waiting queue
    /// and the dock badge. `0` never settles it by time.
    #[dynamic(default = "default_agent_waiting_settle_after_ms")]
    pub waiting_settle_after_ms: u64,

    /// Mark an agent's tab row with a snowflake and the idle time once its
    /// session has made no model request for this many milliseconds -- the
    /// provider's prompt cache has most likely expired, so the next message
    /// re-reads the whole context. Claude and Codex only. `0` turns it off.
    #[dynamic(default = "default_agent_cache_cold_after_ms")]
    pub cache_cold_after_ms: u64,

    /// Treat a sustained burst of pane output as evidence that the agent is
    /// working, even when its visible text says otherwise.
    ///
    /// Agent TUIs redraw their prompt box between steps of a single turn, so
    /// the screen alone reports `waiting` while a tool call is still running --
    /// which stopped the throbber, and with it the repaint chain that drives
    /// every other sidebar animation. Ignored for the focused pane, where the
    /// output would just be your own keystrokes echoing back.
    #[dynamic(default = "default_true")]
    pub activity_from_output: bool,

    /// Treat a working subagent as evidence that its parent agent is working.
    ///
    /// A subagent runs inside its parent's process and may write nothing to the
    /// parent's screen for minutes, so this is the only signal for the case
    /// `activity_from_output` cannot see. Needs `agent_ui.section.enabled`,
    /// which is what populates the herd state the subagents are read from.
    #[dynamic(default = "default_true")]
    pub activity_from_subagents: bool,
}

impl Default for AgentUiConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            show_sidebar_badges: true,
            show_pane_toolbelt: true,
            enable_control_actions: false,
            auto_continue: false,
            show_stop: true,
            detect_processes: true,
            copy_scrollback_lines: default_agent_copy_scrollback_lines(),
            waiting_notification: false,
            toolbelt_position: PaneToolbeltPosition::Top,
            adapters: default_agent_adapters(),
            launcher: AgentLauncherConfig::default(),
            section: AgentSectionConfig::default(),
            visible_identity_signals: default_agent_visible_identity_signals(),
            trust_visible_evidence: true,
            pulse_working_dot: true,
            pulse_period_ms: default_agent_pulse_period_ms(),
            ring_colors: AgentRingColors::default(),
            animations: None,
            dock_badge: true,
            track_exited_unseen: true,
            waiting_ack_ms: default_agent_waiting_ack_ms(),
            waiting_settles_when_seen: true,
            waiting_settle_after_ms: default_agent_waiting_settle_after_ms(),
            cache_cold_after_ms: default_agent_cache_cold_after_ms(),
            activity_from_output: true,
            activity_from_subagents: true,
        }
    }
}

impl AgentUiConfig {
    /// The animation table, with an absent one standing in for all-defaults.
    pub fn resolved_animations(&self) -> &AgentAnimationsConfig {
        static DEFAULTS: std::sync::LazyLock<AgentAnimationsConfig> =
            std::sync::LazyLock::new(AgentAnimationsConfig::default);
        self.animations.as_ref().unwrap_or(&DEFAULTS)
    }

    /// Whether `pulse_working_dot = false` still means what it used to: kill
    /// every animated sidebar element, not just the status dot.
    ///
    /// The key is named for the dot but shipped as the master switch, so it
    /// cannot simply be re-scoped without silently re-enabling motion for
    /// people who already turned it off. Writing *any* `agent_ui.animations`
    /// table — `animations = {}` is enough — opts into the new model, where
    /// `animations.enabled` is the only master switch and `pulse_working_dot`
    /// is nothing but an extra AND-gate on the dot pulse.
    pub fn legacy_animation_kill_switch(&self) -> bool {
        self.animations.is_none() && !self.pulse_working_dot
    }
}

fn default_agent_visible_identity_signals() -> u8 {
    2
}

fn default_agent_pulse_period_ms() -> u64 {
    1600
}

fn default_agent_waiting_ack_ms() -> u64 {
    5000
}

fn default_agent_waiting_settle_after_ms() -> u64 {
    600_000
}

fn default_agent_cache_cold_after_ms() -> u64 {
    3_600_000
}

/// One entry of `tgz_layouts`.
///
/// ```lua
/// config.tgz_layouts = {
///   { name = 'Review', layout = 'AgentPlusShell', cwd = 'ProjectRoot',
///     panes = { { args = { 'claude' } }, { args = { 'lazygit' } }, {} } },
/// }
/// ```
#[derive(Debug, Clone, PartialEq, FromDynamic, ToDynamic)]
pub struct TgzPaneLayout {
    /// What the menus call it, and what `OpenPaneLayout` is given.
    pub name: String,
    /// How the panes are arranged; the first pane takes the main slot.
    #[dynamic(default = "default_tgz_layout_preset")]
    pub layout: crate::keyassignment::PaneLayout,
    /// The panes, in order. Each is a `SpawnCommand`: an empty one is a
    /// shell, and one without a `cwd` starts in the layout's directory.
    #[dynamic(default)]
    pub panes: Vec<SpawnCommand>,
    /// The directory the panes start in: the active pane's, or the project
    /// it belongs to (found with `agent_ui.launcher.project_markers`).
    #[dynamic(default)]
    pub cwd: AgentLauncherCwd,
}

fn default_tgz_layout_preset() -> crate::keyassignment::PaneLayout {
    crate::keyassignment::PaneLayout::MainLeft
}

#[derive(Debug, Clone, FromDynamic, ToDynamic, ConfigMeta)]
pub struct Config {
    /// The font size, measured in points
    #[dynamic(default = "default_font_size")]
    pub font_size: f64,

    #[dynamic(
        default = "default_one_point_oh_f64",
        validate = "validate_line_height"
    )]
    pub line_height: f64,

    #[dynamic(default = "default_one_point_oh_f64")]
    pub cell_width: f64,

    #[dynamic(try_from = "crate::units::OptPixelUnit", default)]
    pub cursor_thickness: Option<Dimension>,

    #[dynamic(try_from = "crate::units::OptPixelUnit", default)]
    pub underline_thickness: Option<Dimension>,

    #[dynamic(try_from = "crate::units::OptPixelUnit", default)]
    pub underline_position: Option<Dimension>,

    #[dynamic(try_from = "crate::units::OptPixelUnit", default)]
    pub strikethrough_position: Option<Dimension>,

    #[dynamic(default)]
    pub allow_square_glyphs_to_overflow_width: AllowSquareGlyphOverflow,

    #[dynamic(default)]
    pub window_decorations: WindowDecorations,

    #[dynamic(default = "default_integrated_title_buttons")]
    pub integrated_title_buttons: Vec<IntegratedTitleButton>,

    #[dynamic(default)]
    pub log_unknown_escape_sequences: bool,

    #[dynamic(default)]
    pub integrated_title_button_alignment: IntegratedTitleButtonAlignment,

    #[dynamic(default)]
    pub integrated_title_button_style: IntegratedTitleButtonStyle,

    #[dynamic(default)]
    pub integrated_title_button_color: IntegratedTitleButtonColor,

    /// When using FontKitXXX font systems, a set of directories to
    /// search ahead of the standard font locations for fonts.
    /// Relative paths are taken to be relative to the directory
    /// from which the config was loaded.
    #[dynamic(default)]
    pub font_dirs: Vec<PathBuf>,

    #[dynamic(default)]
    pub color_scheme_dirs: Vec<PathBuf>,

    /// The DPI to assume
    pub dpi: Option<f64>,

    #[dynamic(default)]
    pub dpi_by_screen: HashMap<String, f64>,

    /// The baseline font to use
    #[dynamic(default)]
    pub font: TextStyle,

    /// An optional set of style rules to select the font based
    /// on the cell attributes
    #[dynamic(default)]
    pub font_rules: Vec<StyleRule>,

    /// When true (the default), PaletteIndex 0-7 are shifted to
    /// bright when the font intensity is bold.  The brightening
    /// doesn't apply to text that is the default color.
    #[dynamic(default)]
    pub bold_brightens_ansi_colors: BoldBrightening,

    /// The color palette
    pub colors: Option<Palette>,

    #[dynamic(default)]
    pub switch_to_last_active_tab_when_closing_tab: bool,

    /// When true, launching a new wezterm instance will prefer
    /// to spawn a new tab into an existing instance.
    /// Otherwise, it will spawn a new window.
    #[dynamic(default)]
    pub prefer_to_spawn_tabs: bool,

    #[dynamic(default)]
    pub window_frame: WindowFrameConfig,

    /// Font to use for CharSelect
    #[dynamic(default)]
    pub char_select_font: Option<TextStyle>,

    #[dynamic(default = "default_char_select_font_size")]
    pub char_select_font_size: f64,

    #[dynamic(default = "default_char_select_fg_color")]
    pub char_select_fg_color: RgbaColor,

    #[dynamic(default = "default_char_select_bg_color")]
    pub char_select_bg_color: RgbaColor,

    /// Font to use for ActivateCommandPalette
    #[dynamic(default)]
    pub command_palette_font: Option<TextStyle>,

    #[dynamic(default = "default_command_palette_font_size")]
    pub command_palette_font_size: f64,

    #[dynamic(
        default = "default_one_point_oh_f64",
        validate = "validate_line_height"
    )]
    pub command_palette_line_height: f64,

    pub command_palette_rows: Option<usize>,
    #[dynamic(default = "default_command_palette_fg_color")]
    pub command_palette_fg_color: RgbaColor,

    #[dynamic(default = "default_command_palette_bg_color")]
    pub command_palette_bg_color: RgbaColor,

    /// Font to use for PaneSelect
    #[dynamic(default)]
    pub pane_select_font: Option<TextStyle>,

    #[dynamic(default = "default_pane_select_font_size")]
    pub pane_select_font_size: f64,

    #[dynamic(default = "default_pane_select_fg_color")]
    pub pane_select_fg_color: RgbaColor,

    #[dynamic(default = "default_pane_select_bg_color")]
    pub pane_select_bg_color: RgbaColor,

    #[dynamic(default)]
    pub tab_bar_style: TabBarStyle,

    #[dynamic(default)]
    pub resolved_palette: Palette,

    /// Use a named color scheme rather than the palette specified
    /// by the colors setting.
    pub color_scheme: Option<String>,

    /// Named color schemes
    #[dynamic(default)]
    pub color_schemes: HashMap<String, Palette>,

    /// How many lines of scrollback you want to retain
    #[dynamic(
        default = "default_scrollback_lines",
        validate = "validate_scrollback_lines"
    )]
    pub scrollback_lines: usize,

    /// If no `prog` is specified on the command line, use this
    /// instead of running the user's shell.
    /// For example, to have `wezterm` always run `top` by default,
    /// you'd use this:
    ///
    /// ```toml
    /// default_prog = ["top"]
    /// ```
    ///
    /// `default_prog` is implemented as an array where the 0th element
    /// is the command to run and the rest of the elements are passed
    /// as the positional arguments to that command.
    pub default_prog: Option<Vec<String>>,

    #[dynamic(default = "default_gui_startup_args")]
    pub default_gui_startup_args: Vec<String>,

    /// Specifies the default current working directory if none is specified
    /// through configuration or OSC 7 (see docs for `default_cwd` for more
    /// info!)
    pub default_cwd: Option<PathBuf>,

    #[dynamic(default)]
    pub exit_behavior: ExitBehavior,

    #[dynamic(default)]
    pub exit_behavior_messaging: ExitBehaviorMessaging,

    #[dynamic(default = "default_clean_exits")]
    pub clean_exit_codes: Vec<u32>,

    #[dynamic(default = "default_true")]
    pub detect_password_input: bool,

    /// Specifies a map of environment variables that should be set
    /// when spawning commands in the local domain.
    /// This is not used when working with remote domains.
    #[dynamic(default)]
    pub set_environment_variables: HashMap<String, String>,

    /// Specifies the height of a new window, expressed in character cells.
    #[dynamic(default = "default_initial_rows", validate = "validate_row_or_col")]
    pub initial_rows: u16,

    #[dynamic(default = "default_true")]
    pub enable_kitty_graphics: bool,
    #[dynamic(default)]
    pub enable_kitty_keyboard: bool,

    /// Whether the terminal should respond to requests to read the
    /// title string.
    /// Disabled by default for security concerns with shells that might
    /// otherwise attempt to execute the response.
    /// <https://marc.info/?l=bugtraq&m=104612710031920&w=2>
    #[dynamic(default)]
    pub enable_title_reporting: bool,

    /// Whether the terminal should respond to DECRQCRA checksum requests.
    /// Disabled by default as it allows programs to read screen contents.
    /// <https://vt100.net/docs/vt510-rm/DECRQCRA.html>
    #[dynamic(default)]
    pub enable_checksum_rectangular_area: bool,

    /// Specifies the width of a new window, expressed in character cells
    #[dynamic(default = "default_initial_cols", validate = "validate_row_or_col")]
    pub initial_cols: u16,

    #[dynamic(default = "default_hyperlink_rules")]
    pub hyperlink_rules: Vec<hyperlink::Rule>,

    /// What to set the TERM variable to
    #[dynamic(default = "default_term")]
    pub term: String,

    #[dynamic(default)]
    pub font_locator: FontLocatorSelection,
    #[dynamic(default)]
    pub font_rasterizer: FontRasterizerSelection,
    #[dynamic(default = "default_colr_rasterizer")]
    pub font_colr_rasterizer: FontRasterizerSelection,
    #[dynamic(default)]
    pub font_shaper: FontShaperSelection,

    #[dynamic(default)]
    pub display_pixel_geometry: DisplayPixelGeometry,
    #[dynamic(default)]
    pub freetype_load_target: FreeTypeLoadTarget,
    #[dynamic(default)]
    pub freetype_render_target: Option<FreeTypeLoadTarget>,
    #[dynamic(default)]
    pub freetype_load_flags: Option<FreeTypeLoadFlags>,

    /// Selects the freetype interpret version to use.
    /// Likely values are 35, 38 and 40 which have different
    /// characteristics with respective to subpixel hinting.
    /// See https://freetype.org/freetype2/docs/subpixel-hinting.html
    pub freetype_interpreter_version: Option<u32>,

    #[dynamic(default)]
    pub freetype_pcf_long_family_names: bool,

    /// Specify the features to enable when using harfbuzz for font shaping.
    /// There is some light documentation here:
    /// <https://harfbuzz.github.io/shaping-opentype-features.html>
    /// but it boils down to allowing opentype feature names to be specified
    /// using syntax similar to the CSS font-feature-settings options:
    /// <https://developer.mozilla.org/en-US/docs/Web/CSS/font-feature-settings>.
    /// The OpenType spec lists a number of features here:
    /// <https://docs.microsoft.com/en-us/typography/opentype/spec/featurelist>
    ///
    /// Options of likely interest will be:
    ///
    /// * `calt` - <https://docs.microsoft.com/en-us/typography/opentype/spec/features_ae#tag-calt>
    /// * `clig` - <https://docs.microsoft.com/en-us/typography/opentype/spec/features_ae#tag-clig>
    ///
    /// If you want to disable ligatures in most fonts, then you may want to
    /// use a setting like this:
    ///
    /// ```toml
    /// harfbuzz_features = ["calt=0", "clig=0", "liga=0"]
    /// ```
    ///
    /// Some fonts make available extended options via stylistic sets.
    /// If you use the [Fira Code font](https://github.com/tonsky/FiraCode),
    /// it lists available stylistic sets here:
    /// <https://github.com/tonsky/FiraCode/wiki/How-to-enable-stylistic-sets>
    ///
    /// and you can set them in wezterm:
    ///
    /// ```toml
    /// # Use this for a zero with a dot rather than a line through it
    /// # when using the Fira Code font
    /// harfbuzz_features = ["zero"]
    /// ```
    #[dynamic(default = "default_harfbuzz_features")]
    pub harfbuzz_features: Vec<String>,

    #[dynamic(default)]
    pub front_end: FrontEndSelection,

    /// Whether to select the higher powered discrete GPU when
    /// the system has a choice of integrated or discrete.
    /// Defaults to low power.
    #[dynamic(default)]
    pub webgpu_power_preference: WebGpuPowerPreference,

    #[dynamic(default)]
    pub webgpu_force_fallback_adapter: bool,

    #[dynamic(default)]
    pub webgpu_preferred_adapter: Option<GpuInfo>,

    #[dynamic(default)]
    pub wsl_domains: Option<Vec<WslDomain>>,

    #[dynamic(default)]
    pub exec_domains: Vec<ExecDomain>,

    #[dynamic(default)]
    pub serial_ports: Vec<SerialDomain>,

    /// The set of unix domains
    #[dynamic(default = "UnixDomain::default_unix_domains")]
    pub unix_domains: Vec<UnixDomain>,

    #[dynamic(default)]
    pub ssh_domains: Option<Vec<SshDomain>>,

    #[dynamic(default)]
    pub ssh_backend: SshBackend,

    /// When running in server mode, defines configuration for
    /// each of the endpoints that we'll listen for connections
    #[dynamic(default)]
    pub tls_servers: Vec<TlsDomainServer>,

    /// The set of tls domains that we can connect to as a client
    #[dynamic(default)]
    pub tls_clients: Vec<TlsDomainClient>,

    /// Constrains the rate at which the multiplexer client will
    /// speculatively fetch line data.
    /// This helps to avoid saturating the link between the client
    /// and server if the server is dumping a large amount of output
    /// to the client.
    #[dynamic(default = "default_ratelimit_line_prefetches_per_second")]
    pub ratelimit_mux_line_prefetches_per_second: u32,

    /// The buffer size used by parse_buffered_data in the mux module.
    /// This should not be too large, otherwise the processing cost
    /// of applying a batch of actions to the terminal will be too
    /// high and the user experience will be laggy and less responsive.
    #[dynamic(default = "default_mux_output_parser_buffer_size")]
    pub mux_output_parser_buffer_size: usize,

    #[dynamic(default = "default_true")]
    pub mux_enable_ssh_agent: bool,

    #[dynamic(default)]
    pub default_ssh_auth_sock: Option<String>,

    /// How many ms to delay after reading a chunk of output
    /// in order to try to coalesce fragmented writes into
    /// a single bigger chunk of output and reduce the chances
    /// observing "screen tearing" with un-synchronized output
    #[dynamic(default = "default_mux_output_parser_coalesce_delay_ms")]
    pub mux_output_parser_coalesce_delay_ms: u64,

    #[dynamic(default = "default_mux_env_remove")]
    pub mux_env_remove: Vec<String>,

    #[dynamic(default)]
    pub keys: Vec<Key>,
    #[dynamic(default)]
    pub key_tables: HashMap<String, Vec<Key>>,

    #[dynamic(default = "default_bypass_mouse_reporting_modifiers")]
    pub bypass_mouse_reporting_modifiers: Modifiers,

    #[dynamic(default)]
    pub debug_key_events: bool,

    #[dynamic(default)]
    pub normalize_output_to_unicode_nfc: bool,

    #[dynamic(default)]
    pub disable_default_key_bindings: bool,
    pub leader: Option<LeaderKey>,

    #[dynamic(default = "default_num_alphabet")]
    pub launcher_alphabet: String,

    #[dynamic(default)]
    pub disable_default_quick_select_patterns: bool,
    #[dynamic(default)]
    pub quick_select_patterns: Vec<String>,
    #[dynamic(default = "default_alphabet")]
    pub quick_select_alphabet: String,
    #[dynamic(default)]
    pub quick_select_remove_styling: bool,

    #[dynamic(default)]
    pub mouse_bindings: Vec<Mouse>,
    #[dynamic(default)]
    pub disable_default_mouse_bindings: bool,

    #[dynamic(default)]
    pub daemon_options: DaemonOptions,

    #[dynamic(default)]
    pub send_composed_key_when_left_alt_is_pressed: bool,

    #[dynamic(default = "default_true")]
    pub send_composed_key_when_right_alt_is_pressed: bool,

    #[dynamic(default = "default_macos_forward_mods")]
    pub macos_forward_to_ime_modifier_mask: Modifiers,

    #[dynamic(default)]
    pub treat_left_ctrlalt_as_altgr: bool,

    /// If true, the `Backspace` and `Delete` keys generate `Delete` and `Backspace`
    /// keypresses, respectively, rather than their normal keycodes.
    /// On macOS the default for this is true because its Backspace key
    /// is labeled as Delete and things are backwards.
    #[dynamic(default = "default_swap_backspace_and_delete")]
    pub swap_backspace_and_delete: bool,

    /// If true, display the tab bar UI at the top of the window.
    /// The tab bar shows the titles of the tabs and which is the
    /// active tab.  Clicking on a tab activates it.
    #[dynamic(default = "default_true")]
    pub enable_tab_bar: bool,
    #[dynamic(default = "default_true")]
    pub use_fancy_tab_bar: bool,

    #[dynamic(default)]
    pub tab_bar_at_bottom: bool,

    #[dynamic(default = "default_true")]
    pub mouse_wheel_scrolls_tabs: bool,

    /// If true, tab bar titles are prefixed with the tab index
    #[dynamic(default = "default_true")]
    pub show_tab_index_in_tab_bar: bool,

    #[dynamic(default = "default_true")]
    pub show_tabs_in_tab_bar: bool,

    #[dynamic(default = "default_true")]
    pub show_new_tab_button_in_tab_bar: bool,

    #[dynamic(default = "default_true")]
    pub show_close_tab_button_in_tabs: bool,

    /// If true, right-clicking a tab's × (close) button opens a submenu
    /// offering to close tabs above, below, or all other tabs. Silent
    /// (no per-tab confirmation overlay) — left-click × still prompts.
    #[dynamic(default = "default_true")]
    pub tab_close_context_menu: bool,

    /// If true, show_tab_index_in_tab_bar uses a zero-based index.
    /// The default is false and the tab shows a one-based index.
    #[dynamic(default)]
    pub tab_and_split_indices_are_zero_based: bool,

    /// Specifies the maximum width that a tab can have in the
    /// tab bar.  Defaults to 16 glyphs in width.
    #[dynamic(default = "default_tab_max_width")]
    pub tab_max_width: usize,

    /// If true, hide the tab bar if the window only has a single tab.
    #[dynamic(default)]
    pub hide_tab_bar_if_only_one_tab: bool,

    /// If true, use the vertical sidebar as the primary tab UI.
    #[dynamic(default = "default_true")]
    pub sidebar_enabled: bool,

    /// Width of the expanded sidebar in pixels, calibrated for a 2x (Retina)
    /// display. On lower-density displays it scales down proportionally so the
    /// sidebar keeps a consistent physical size rather than dominating the
    /// screen. A manual drag-resize overrides this and is kept verbatim.
    #[dynamic(default = "default_sidebar_width_px")]
    pub sidebar_width_px: usize,

    /// Width of the collapsed sidebar in pixels, calibrated for a 2x (Retina)
    /// display; scales with display density like `sidebar_width_px`.
    #[dynamic(default = "default_sidebar_collapsed_width_px")]
    pub sidebar_collapsed_width_px: usize,

    /// If true, keep the sidebar collapsed until hovered.
    #[dynamic(default = "default_true")]
    pub sidebar_auto_hide: bool,

    /// Which side of the window hosts the vertical sidebar.
    #[dynamic(default)]
    pub sidebar_position: SidebarPosition,

    /// Where the sidebar takes its colours from.
    #[dynamic(default)]
    pub sidebar_theme: SidebarTheme,

    /// Row density for sidebar tab entries.
    #[dynamic(default)]
    pub sidebar_tab_density: SidebarTabDensity,

    /// Whether `+ New Tab` is filled with its colour or drawn plain.
    #[dynamic(default)]
    pub sidebar_new_tab_style: SidebarNewTabStyle,

    /// Source used for sidebar tab titles.
    #[dynamic(default)]
    pub sidebar_tab_title_source: SidebarTabTitleSource,

    /// Metadata lines to show for sidebar tabs when available.
    #[dynamic(default = "default_sidebar_tab_metadata")]
    pub sidebar_tab_metadata: Vec<SidebarTabMetadata>,

    /// If true, show extra details on sidebar tab hover.
    #[dynamic(default)]
    pub sidebar_tab_hover_details: bool,

    /// Show the TCP ports a tab's programs listen on (`:3000`) on its sidebar
    /// row; a click opens `http://localhost:<port>`.
    #[dynamic(default = "default_true")]
    pub sidebar_show_ports: bool,

    /// Show the pull request of a tab's branch (open, draft, merged, checks
    /// failing) on its sidebar row. Needs the GitHub CLI, `gh`, on PATH.
    #[dynamic(default = "default_true")]
    pub sidebar_show_pr_status: bool,

    /// If true, show a slim scrollbar for the sidebar tab list when tabs overflow.
    #[dynamic(default = "default_true")]
    pub sidebar_scroll_bar: bool,

    /// The host a left-click on the sidebar SSH button connects to: an
    /// `ssh_domains` name or a `~/.ssh/config` alias. Unset, the button
    /// connects to the host used most recently, and opens the host menu
    /// when there is none yet. A right-click always opens the menu.
    #[dynamic(default)]
    pub sidebar_ssh_default_host: Option<String>,

    /// The sidebar footer's buttons as rows, top to bottom; the buttons of
    /// a row share it equally. Each name is a `SidebarFooterItem`
    /// (`'Worktree'`, `'Changes'`, `'Toolbelt'`, `'SecureInput'`, `'Agent'`,
    /// `'Ssh'`, `'NewTab'`, `'Sessions'`, `'Usage'`, `'Settings'`,
    /// `'CommandPalette'`, `'SplitRight'`, `'SplitDown'`, `'Tower'`,
    /// `'Mosh'`, `'Et'`, `'agent:<adapter>'`, `'agent-tab:<adapter>'`,
    /// `'custom:<id>'`); one that is left out is not shown. Unset, the
    /// footer is the built-in layout, or the one arranged by dragging
    /// ("Customize buttons…"); setting it here takes precedence and turns
    /// dragging off.
    #[dynamic(default)]
    pub sidebar_footer: Option<Vec<Vec<SidebarFooterItem>>>,

    /// Relative widths of the sidebar footer's buttons within their row,
    /// by `SidebarFooterItem` name; a button that is not named weighs 1.
    /// `{ NewTab = 2 }` makes New Tab twice as wide as each button beside
    /// it. Like `sidebar_footer`, setting it takes precedence over what was
    /// arranged by dragging.
    #[dynamic(default)]
    pub sidebar_footer_weights: HashMap<String, f64>,

    /// Buttons of your own for the sidebar footer, by id. One is placed
    /// with "Customize buttons" and its `+`, or as `'custom:<id>'` in
    /// `sidebar_footer`.
    #[dynamic(default)]
    pub sidebar_buttons: HashMap<String, SidebarButtonConfig>,

    /// Pane layouts of your own: a new tab with a command per pane,
    /// arranged as a preset. Listed in the Layouts menu and the new-tab
    /// menu, and opened by name with `OpenPaneLayout` (TGZTerminal).
    #[dynamic(default)]
    pub tgz_layouts: Vec<TgzPaneLayout>,

    /// Most buttons one row of the sidebar footer holds, 1 to 7. A longer
    /// row in `sidebar_footer` continues on the next one; when dragging, a
    /// full row takes no more.
    #[dynamic(default = "default_sidebar_footer_max_per_row")]
    pub sidebar_footer_max_per_row: usize,

    /// Whether and how the sidebar groups its tabs; see `SidebarTabGrouping`.
    #[dynamic(default)]
    pub sidebar_tab_grouping: SidebarTabGrouping,

    /// Font of the sidebar's own text: labels, menus, tooltips. Unset, it is
    /// the window frame font (`window_frame.font`), which defaults to the
    /// bundled Roboto. The terminal font stays the fallback, so icon glyphs
    /// keep resolving.
    #[dynamic(default)]
    pub sidebar_font: Option<TextStyle>,

    /// Size of `sidebar_font` in points. It follows the display's DPI but not
    /// the terminal font size, so zooming the terminal leaves the sidebar alone.
    #[dynamic(default = "default_sidebar_font_size")]
    pub sidebar_font_size: f64,

    /// Size of the tab list's text (tab rows, group headers, pane and
    /// subagent rows), in points. Unset follows `sidebar_font_size`.
    #[dynamic(default)]
    pub sidebar_tab_font_size: Option<f64>,

    /// Size of the Agents section's text, in points. Unset follows
    /// `sidebar_font_size`.
    #[dynamic(default)]
    pub sidebar_agents_font_size: Option<f64>,

    /// Size of the sidebar's buttons and search field, in points. Unset
    /// follows `sidebar_font_size`.
    #[dynamic(default)]
    pub sidebar_button_font_size: Option<f64>,

    /// Title bar text when no `format-window-title` handler sets one: the
    /// app's name. False gives upstream's title (the active pane's, with
    /// `[n/m]` when there are several tabs).
    #[dynamic(default = "default_true")]
    pub window_title_app_name: bool,

    /// Colour overrides for the fork's chrome; see `SidebarColorsConfig`.
    #[dynamic(default)]
    pub sidebar_colors: SidebarColorsConfig,

    /// File browser pane behavior.
    #[dynamic(default)]
    pub file_browser: FileBrowserConfig,

    /// The experimental Tower tab. Off unless switched on here, and only in
    /// builds made with `TGZ_TOWER=1`.
    #[dynamic(default)]
    pub tower: TowerConfig,

    /// Vendor-neutral agent telemetry behavior.
    #[dynamic(default)]
    pub agent_telemetry: AgentTelemetryConfig,

    /// Vendor-neutral agent detection and lightweight pane controls.
    #[dynamic(default)]
    pub agent_ui: AgentUiConfig,

    /// Which system notifications show, with a master switch; see
    /// [`TgzNotificationsConfig`].
    #[dynamic(default)]
    pub tgz_notifications: TgzNotificationsConfig,

    /// The floating per-pane toolbelt strip on panes with no agent.
    #[dynamic(default)]
    pub pane_toolbelt: PaneToolbeltConfig,

    /// Masking of token-shaped strings on screen and in pane Copy actions.
    #[dynamic(default)]
    pub secret_masking: SecretMaskingConfig,

    /// Shells and domains offered by the sidebar new-tab dropdown.
    #[dynamic(default)]
    pub new_tab_menu: NewTabMenuConfig,

    /// What the sidebar search field finds besides tabs (TGZTerminal).
    #[dynamic(default)]
    pub sidebar_search: SidebarSearchConfig,

    /// Optional multiline input composer for agent panes.
    #[dynamic(default)]
    pub rich_input: RichInputConfig,

    /// Experimental assist features: Ask panel, command blocks, MCP channel.
    #[dynamic(default)]
    pub assist: AssistConfig,

    /// The "Changes" panel showing working-copy diffs beside the active pane.
    #[dynamic(default)]
    pub diff_panel: DiffPanelConfig,

    #[dynamic(default = "default_true")]
    pub enable_scroll_bar: bool,

    /// If true, hide the terminal scroll bar unless it is active, hovered,
    /// or the viewport is scrolled back.
    #[dynamic(default)]
    pub scroll_bar_auto_hide: bool,

    #[dynamic(try_from = "crate::units::PixelUnit", default = "default_half_cell")]
    pub min_scroll_bar_height: Dimension,

    /// If false, do not try to use a Wayland protocol connection
    /// when starting the gui frontend, and instead use X11.
    /// This option is only considered on X11/Wayland systems and
    /// has no effect on macOS or Windows.
    /// The default is true.
    #[dynamic(default = "default_true")]
    pub enable_wayland: bool,
    #[dynamic(default)]
    pub enable_zwlr_output_manager: bool,

    /// Whether to prefer EGL over other GL implementations.
    /// EGL on Windows has jankier resize behavior than WGL (which
    /// is used if EGL is unavailable), but EGL survives graphics
    /// driver updates without breaking and losing your work.
    #[dynamic(default = "default_prefer_egl")]
    pub prefer_egl: bool,

    #[dynamic(default = "default_true")]
    pub custom_block_glyphs: bool,
    #[dynamic(default = "default_true")]
    pub anti_alias_custom_block_glyphs: bool,

    /// Controls the amount of padding to use around the terminal cell area
    #[dynamic(default)]
    pub window_padding: WindowPadding,

    #[dynamic(default)]
    pub window_content_alignment: WindowContentAlignment,

    /// Specifies the path to a background image attachment file.
    /// The file can be any image format that the rust `image`
    /// crate is able to identify and load.
    /// A window background image is rendered into the background
    /// of the window before any other content.
    ///
    /// The image will be scaled to fit the window.
    #[dynamic(default)]
    pub window_background_image: Option<PathBuf>,
    #[dynamic(default)]
    pub window_background_gradient: Option<Gradient>,
    #[dynamic(default)]
    pub window_background_image_hsb: Option<HsbTransform>,
    #[dynamic(default)]
    pub foreground_text_hsb: HsbTransform,

    #[dynamic(default)]
    pub background: Vec<BackgroundLayer>,

    /// Only works on MacOS
    #[dynamic(default)]
    pub macos_window_background_blur: i64,

    /// Only works on KDE Wayland
    #[dynamic(
        default,
        deprecated = "this option has been replaced with `wayland_window_background_blur` and will be removed in a future release"
    )]
    pub kde_window_background_blur: bool,

    /// Only works on Wayland compositors that support ext-background-effect-v1 protocol
    #[dynamic(default)]
    pub wayland_window_background_blur: bool,

    /// Only works on Windows
    #[dynamic(default)]
    pub win32_system_backdrop: SystemBackdrop,

    #[dynamic(default = "default_win32_acrylic_accent_color")]
    pub win32_acrylic_accent_color: RgbaColor,

    /// Specifies the alpha value to use when rendering the background
    /// of the window.  The background is taken either from the
    /// window_background_image, or if there is none, the background
    /// color of the cell in the current position.
    /// The default is 1.0 which is 100% opaque.  Setting it to a number
    /// between 0.0 and 1.0 will allow for the screen behind the window
    /// to "shine through" to varying degrees.
    /// This only works on systems with a compositing window manager.
    /// Setting opacity to a value other than 1.0 can impact render
    /// performance.
    #[dynamic(default = "default_one_point_oh")]
    pub window_background_opacity: f32,

    /// inactive_pane_hue, inactive_pane_saturation and
    /// inactive_pane_brightness allow for transforming the color
    /// of inactive panes.
    /// The pane colors are converted to HSV values and multiplied
    /// by these values before being converted back to RGB to
    /// use in the display.
    ///
    /// The default is 1.0 which leaves the values as-is.
    ///
    /// Modifying the hue changes the hue of the color by rotating
    /// it through the color wheel.  It is not as useful as the
    /// other components, but is available "for free" as part of
    /// the colorspace conversion.
    ///
    /// Modifying the saturation can add or reduce the amount of
    /// "colorfulness".  Making the value smaller can make it appear
    /// more washed out.
    ///
    /// Modifying the brightness can be used to dim or increase
    /// the perceived amount of light.
    ///
    /// The range of these values is 0.0 and up; they are used to
    /// multiply the existing values, so the default of 1.0
    /// preserves the existing component, whilst 0.5 will reduce
    /// it by half, and 2.0 will double the value.
    ///
    /// A subtle dimming effect can be achieved by setting:
    /// inactive_pane_saturation = 0.9
    /// inactive_pane_brightness = 0.8
    #[dynamic(default = "default_inactive_pane_hsb")]
    pub inactive_pane_hsb: HsbTransform,

    #[dynamic(default = "default_one_point_oh")]
    pub text_background_opacity: f32,

    /// Specifies how often a blinking cursor transitions between visible
    /// and invisible, expressed in milliseconds.
    /// Setting this to 0 disables blinking.
    /// Note that this value is approximate due to the way that the system
    /// event loop schedulers manage timers; non-zero values will be at
    /// least the interval specified with some degree of slop.
    #[dynamic(default = "default_cursor_blink_rate")]
    pub cursor_blink_rate: u64,
    #[dynamic(default = "linear_ease")]
    pub cursor_blink_ease_in: EasingFunction,
    #[dynamic(default = "linear_ease")]
    pub cursor_blink_ease_out: EasingFunction,

    #[dynamic(default = "default_anim_fps")]
    pub animation_fps: u8,

    #[dynamic(default)]
    pub text_min_contrast_ratio: Option<f32>,

    #[dynamic(default)]
    pub force_reverse_video_cursor: bool,
    #[dynamic(default = "default_reverse_video_cursor_min_contrast")]
    pub reverse_video_cursor_min_contrast: f32,

    /// Specifies the default cursor style.  various escape sequences
    /// can override the default style in different situations (eg:
    /// an editor can change it depending on the mode), but this value
    /// controls how the cursor appears when it is reset to default.
    /// The default is `SteadyBlock`.
    /// Acceptable values are `SteadyBlock`, `BlinkingBlock`,
    /// `SteadyUnderline`, `BlinkingUnderline`, `SteadyBar`,
    /// and `BlinkingBar`.
    #[dynamic(default)]
    pub default_cursor_style: DefaultCursorStyle,

    /// Specifies how often blinking text (normal speed) transitions
    /// between visible and invisible, expressed in milliseconds.
    /// Setting this to 0 disables slow text blinking.  Note that this
    /// value is approximate due to the way that the system event loop
    /// schedulers manage timers; non-zero values will be at least the
    /// interval specified with some degree of slop.
    #[dynamic(default = "default_text_blink_rate")]
    pub text_blink_rate: u64,
    #[dynamic(default = "linear_ease")]
    pub text_blink_ease_in: EasingFunction,
    #[dynamic(default = "linear_ease")]
    pub text_blink_ease_out: EasingFunction,

    /// Specifies how often blinking text (rapid speed) transitions
    /// between visible and invisible, expressed in milliseconds.
    /// Setting this to 0 disables rapid text blinking.  Note that this
    /// value is approximate due to the way that the system event loop
    /// schedulers manage timers; non-zero values will be at least the
    /// interval specified with some degree of slop.
    #[dynamic(default = "default_text_blink_rate_rapid")]
    pub text_blink_rate_rapid: u64,
    #[dynamic(default = "linear_ease")]
    pub text_blink_rapid_ease_in: EasingFunction,
    #[dynamic(default = "linear_ease")]
    pub text_blink_rapid_ease_out: EasingFunction,

    /// If true, the mouse cursor will be hidden while typing.
    /// This option is true by default.
    #[dynamic(default = "default_true")]
    pub hide_mouse_cursor_when_typing: bool,

    /// If non-zero, specifies the period (in seconds) at which various
    /// statistics are logged.  Note that there is a minimum period of
    /// 10 seconds.
    #[dynamic(default)]
    pub periodic_stat_logging: u64,

    /// If false, do not scroll to the bottom of the terminal when
    /// you send input to the terminal.
    /// The default is to scroll to the bottom when you send input
    /// to the terminal.
    #[dynamic(default = "default_true")]
    pub scroll_to_bottom_on_input: bool,

    #[dynamic(default = "default_true")]
    pub use_ime: bool,
    #[dynamic(default)]
    pub xim_im_name: Option<String>,
    #[dynamic(default)]
    pub ime_preedit_rendering: ImePreeditRendering,

    #[dynamic(default)]
    pub notification_handling: NotificationHandling,

    #[dynamic(default = "default_true")]
    pub use_dead_keys: bool,

    #[dynamic(default)]
    pub launch_menu: Vec<SpawnCommand>,

    #[dynamic(default)]
    pub use_box_model_render: bool,

    /// When true, watch the config file and reload it automatically
    /// when it is detected as changing.
    #[dynamic(default = "default_true")]
    pub automatically_reload_config: bool,

    /// Periodically ask the GitHub API whether a newer release exists and,
    /// if so, show a notification linking this platform's release artifact.
    /// Nothing is ever downloaded or installed without the user acting on
    /// that notification.
    #[dynamic(default = "default_check_for_updates")]
    pub check_for_updates: bool,
    #[dynamic(
        default,
        deprecated = "this option no longer does anything and will be removed in a future release"
    )]
    pub show_update_window: bool,

    #[dynamic(default = "default_update_interval")]
    pub check_for_updates_interval_seconds: u64,

    /// When set to true, use the CSI-U encoding scheme as described
    /// in http://www.leonerd.org.uk/hacks/fixterms/
    /// This is off by default because @wez and @jsgf find the shift-space
    /// mapping annoying in vim :-p
    #[dynamic(default)]
    pub enable_csi_u_key_encoding: bool,

    #[dynamic(default)]
    pub window_close_confirmation: WindowCloseConfirmation,

    #[dynamic(default)]
    pub native_macos_fullscreen_mode: bool,

    #[dynamic(default)]
    pub macos_fullscreen_extend_behind_notch: bool,

    #[dynamic(default = "default_word_boundary")]
    pub selection_word_boundary: String,

    #[dynamic(default = "default_enq_answerback")]
    pub enq_answerback: String,

    #[dynamic(default)]
    pub adjust_window_size_when_changing_font_size: Option<bool>,

    #[dynamic(default = "default_tiling_desktop_environments")]
    pub tiling_desktop_environments: Vec<String>,

    #[dynamic(default)]
    pub use_resize_increments: bool,

    #[dynamic(
        default = "default_one_point_oh",
        validate = "validate_mouse_scroll_factor"
    )]
    pub mouse_scroll_factor: f32,

    #[dynamic(default)]
    pub mouse_scroll_alternate_buffer_emulation: ScrollEmulation,

    #[dynamic(
        default,
        deprecated = "this option has been replaced with `mouse_scroll_alternate_buffer_emulation`, and will be removed in a future release"
    )]
    pub alternate_buffer_wheel_scroll_speed: Option<u8>,

    /// TGZTerminal: when a wheel event lands on a pane that is on the
    /// alternate screen while the pane's own shell is in front, or after a
    /// shell marked its prompt there (OSC 133; the full-screen program that
    /// switched died without switching back), return the pane to the primary
    /// screen first, so the wheel scrolls output instead of stepping through
    /// shell history. Behind ssh/et/mosh only the prompt mark counts;
    /// `LeaveAlternateScreen` is the manual fix when the remote shell sends
    /// none.
    #[dynamic(default = "default_true")]
    pub heal_stranded_alt_screen: bool,

    /// TGZTerminal (macOS): hold Secure Keyboard Entry
    /// (`EnableSecureEventInput`) automatically while the focused window's
    /// active pane is at a password prompt (local echo off, canonical input
    /// on). Released the moment the prompt ends or the window loses focus.
    /// The manual toggle (app menu, sidebar lock, `ToggleSecureKeyboardEntry`)
    /// works regardless of this setting. Ignored on other platforms.
    #[dynamic(default = "default_true")]
    pub macos_secure_keyboard_entry_auto: bool,

    /// Pane keys in the style of iTerm2 and cmux on top of the upstream
    /// ones: Cmd+D / Cmd+Shift+D split right / down, Cmd+Opt+Arrows move
    /// focus, Cmd+Ctrl+Arrows resize, Cmd+Shift+Return zooms, Cmd+Opt+=
    /// balances and Cmd+Opt+L opens the layout menu. Like every default key
    /// they give way to the user's own bindings (TGZTerminal).
    #[dynamic(default = "default_true")]
    pub tgz_pane_keys: bool,

    #[dynamic(default = "default_status_update_interval")]
    pub status_update_interval: u64,

    #[dynamic(default)]
    pub experimental_pixel_positioning: bool,

    #[dynamic(default)]
    pub ignore_svg_fonts: bool,

    #[dynamic(default)]
    pub bidi_enabled: bool,

    #[dynamic(default)]
    pub bidi_direction: ParagraphDirectionHint,

    #[dynamic(default = "default_stateless_process_list")]
    pub skip_close_confirmation_for_processes_named: Vec<String>,

    #[dynamic(default = "default_true")]
    pub quit_when_all_windows_are_closed: bool,

    #[dynamic(default = "default_true")]
    pub warn_about_missing_glyphs: bool,

    #[dynamic(default)]
    pub sort_fallback_fonts_by_coverage: bool,

    #[dynamic(default)]
    pub search_font_dirs_for_fallback: bool,

    #[dynamic(default)]
    pub use_cap_height_to_scale_fallback_fonts: bool,

    #[dynamic(default)]
    pub swallow_mouse_click_on_pane_focus: bool,

    #[dynamic(default = "default_swallow_mouse_click_on_window_focus")]
    pub swallow_mouse_click_on_window_focus: bool,

    #[dynamic(default)]
    pub pane_focus_follows_mouse: bool,

    #[dynamic(default = "default_true")]
    pub unzoom_on_switch_pane: bool,

    #[dynamic(default = "default_max_fps")]
    pub max_fps: u64,

    #[dynamic(default = "default_shape_cache_size")]
    pub shape_cache_size: usize,
    #[dynamic(default = "default_line_state_cache_size")]
    pub line_state_cache_size: usize,
    #[dynamic(default = "default_line_quad_cache_size")]
    pub line_quad_cache_size: usize,
    #[dynamic(default = "default_line_to_ele_shape_cache_size")]
    pub line_to_ele_shape_cache_size: usize,
    #[dynamic(default = "default_glyph_cache_image_cache_size")]
    pub glyph_cache_image_cache_size: usize,

    #[dynamic(default)]
    pub visual_bell: VisualBell,

    #[dynamic(default)]
    pub audible_bell: AudibleBell,

    #[dynamic(default)]
    pub canonicalize_pasted_newlines: Option<NewlineCanon>,

    #[dynamic(default = "default_unicode_version")]
    pub unicode_version: u8,

    #[dynamic(default)]
    pub treat_east_asian_ambiguous_width_as_wide: bool,

    #[dynamic(default)]
    pub cell_widths: Option<Vec<CellWidth>>,

    #[dynamic(default = "default_true")]
    pub allow_download_protocols: bool,

    #[dynamic(default = "default_true")]
    pub allow_win32_input_mode: bool,

    #[dynamic(default)]
    pub default_domain: Option<String>,

    #[dynamic(default)]
    pub default_mux_server_domain: Option<String>,

    #[dynamic(default)]
    pub default_workspace: Option<String>,

    #[dynamic(default)]
    pub xcursor_theme: Option<String>,

    #[dynamic(default)]
    pub xcursor_size: Option<u32>,

    #[dynamic(default)]
    pub key_map_preference: KeyMapPreference,

    #[dynamic(default)]
    pub quote_dropped_files: DroppedFileQuoting,

    #[dynamic(default)]
    pub ui_key_cap_rendering: UIKeyCapRendering,

    #[dynamic(default = "default_one")]
    pub palette_max_key_assigments_for_action: usize,

    #[dynamic(default = "default_ulimit_nofile")]
    pub ulimit_nofile: u64,

    #[dynamic(default = "default_ulimit_nproc")]
    pub ulimit_nproc: u64,
}
impl_lua_conversion_dynamic!(Config);

fn default_one() -> usize {
    1
}

fn default_ulimit_nofile() -> u64 {
    2048
}

fn default_ulimit_nproc() -> u64 {
    2048
}

impl Default for Config {
    fn default() -> Self {
        // Ask FromDynamic to provide the defaults based on the attributes
        // specified in the struct so that we don't have to repeat
        // the same thing in a different form down here
        Config::from_dynamic(
            &wezterm_dynamic::Value::Object(Default::default()),
            Default::default(),
        )
        .unwrap()
    }
}

/// Config file candidates, highest precedence first, before the
/// `WEZTERM_CONFIG_FILE` and `--config-file` overrides are prepended.
///
/// `portable_exe_dir` is `Some` only in portable mode (see
/// `config::portable_exe_dir`). Historically a `wezterm.lua` next to the
/// executable always won on Windows — right for a thumb drive, wrong for an
/// installed app, where that directory belongs to the installer rather than to
/// the user.
pub(crate) fn config_file_candidates(
    home: &Path,
    config_dirs: &[PathBuf],
    portable_exe_dir: Option<&Path>,
) -> Vec<PathPossibility> {
    let mut paths = vec![PathPossibility::optional(home.join(".wezterm.lua"))];
    for dir in config_dirs {
        paths.push(PathPossibility::optional(dir.join("wezterm.lua")));
    }
    if let Some(dir) = portable_exe_dir {
        paths.insert(0, PathPossibility::optional(dir.join("wezterm.lua")));
    }
    paths
}

/// Colour scheme directories, highest precedence first.
pub(crate) fn color_scheme_dir_candidates(
    configured: &[PathBuf],
    config_dirs: &[PathBuf],
    portable_exe_dir: Option<&Path>,
) -> Vec<PathBuf> {
    let mut paths = configured.to_vec();
    for dir in config_dirs {
        paths.push(dir.join("colors"));
    }
    if let Some(dir) = portable_exe_dir {
        paths.insert(0, dir.join("colors"));
    }
    paths
}

/// Tell a portable user, once, why the config beside their executable stopped
/// being read.
///
/// This warning is the only signal someone upgrading from a portable layout gets
/// that the rule changed, so it names the marker and where the config should go.
fn warn_about_ignored_exe_dir_config() {
    use std::sync::Once;
    static WARNED: Once = Once::new();
    if !cfg!(windows) || crate::portable_mode() {
        return;
    }
    WARNED.call_once(|| {
        let Some(dir) = crate::EXE_DIR.as_deref() else {
            return;
        };
        let candidate = dir.join("wezterm.lua");
        if !candidate.is_file() {
            return;
        }
        log::warn!(
            "ignoring {}: it is next to the executable but there is no `{}` marker file there. \
             Create an empty `{}` beside the executable to enable portable mode, or move the \
             config to {}",
            candidate.display(),
            crate::PORTABLE_MARKER,
            crate::PORTABLE_MARKER,
            HOME_DIR.join(".wezterm.lua").display(),
        );
    });
}

impl Config {
    pub fn load() -> LoadedConfig {
        Self::load_with_overrides(&wezterm_dynamic::Value::default())
    }

    /// Lines to scroll per mouse wheel tick.
    ///
    /// `default_base` is scaled by the configured `mouse_scroll_factor`.
    /// The caller supplies `default_base` so that the platform default may come from the OS.
    pub fn mouse_scroll_lines_per_tick(&self, default_base: f64) -> f64 {
        default_base * self.mouse_scroll_factor as f64
    }

    /// It is relatively expensive to parse all the ssh config files,
    /// so we defer producing the default list until someone explicitly
    /// asks for it
    pub fn ssh_domains(&self) -> Vec<SshDomain> {
        if let Some(domains) = &self.ssh_domains {
            domains.clone()
        } else {
            SshDomain::default_domains()
        }
    }

    pub fn wsl_domains(&self) -> Vec<WslDomain> {
        if let Some(domains) = &self.wsl_domains {
            domains.clone()
        } else {
            WslDomain::default_domains()
        }
    }

    pub fn update_ulimit(&self) -> anyhow::Result<()> {
        #[cfg(unix)]
        {
            use nix::sys::resource::{getrlimit, rlim_t, setrlimit, Resource};
            use std::convert::TryInto;

            let (no_file_soft, no_file_hard) = getrlimit(Resource::RLIMIT_NOFILE)?;

            let ulimit_nofile: rlim_t = self.ulimit_nofile.try_into().with_context(|| {
                format!(
                    "ulimit_nofile value {} is out of range for this system",
                    self.ulimit_nofile
                )
            })?;

            if no_file_soft < ulimit_nofile {
                setrlimit(
                    Resource::RLIMIT_NOFILE,
                    ulimit_nofile.min(no_file_hard),
                    no_file_hard,
                )
                .with_context(|| {
                    format!(
                        "raise RLIMIT_NOFILE from {no_file_soft} to ulimit_nofile {}",
                        ulimit_nofile
                    )
                })?;
            }
        }

        #[cfg(all(unix, not(target_os = "macos")))]
        {
            use nix::sys::resource::{getrlimit, rlim_t, setrlimit, Resource};
            use std::convert::TryInto;

            let (nproc_soft, nproc_hard) = getrlimit(Resource::RLIMIT_NPROC)?;

            let ulimit_nproc: rlim_t = self.ulimit_nproc.try_into().with_context(|| {
                format!(
                    "ulimit_nproc value {} is out of range for this system",
                    self.ulimit_nproc
                )
            })?;

            if nproc_soft < ulimit_nproc {
                setrlimit(
                    Resource::RLIMIT_NPROC,
                    ulimit_nproc.min(nproc_hard),
                    nproc_hard,
                )
                .with_context(|| {
                    format!(
                        "raise RLIMIT_NPROC from {nproc_soft} to ulimit_nproc {}",
                        ulimit_nproc
                    )
                })?;
            }
        }

        Ok(())
    }

    pub fn load_with_overrides(overrides: &wezterm_dynamic::Value) -> LoadedConfig {
        // Note that the directories crate has methods for locating project
        // specific config directories, but only returns one of them, not
        // multiple.  In addition, it spawns a lot of subprocesses,
        // so we do this bit "by-hand"

        let mut paths = config_file_candidates(&HOME_DIR, &CONFIG_DIRS, crate::portable_exe_dir());
        warn_about_ignored_exe_dir_config();

        if let Some(path) = std::env::var_os("WEZTERM_CONFIG_FILE") {
            log::trace!("Note: WEZTERM_CONFIG_FILE is set in the environment");
            paths.insert(0, PathPossibility::required(path.into()));
        }

        if let Some(path) = CONFIG_FILE_OVERRIDE.lock().unwrap().as_ref() {
            log::trace!("Note: config file override is set");
            paths.insert(0, PathPossibility::required(path.clone()));
        }

        for path_item in &paths {
            if CONFIG_SKIP.load(Ordering::Relaxed) {
                break;
            }

            match Self::try_load(path_item, overrides) {
                Err(err) => {
                    return LoadedConfig {
                        config: Err(err),
                        file_name: Some(path_item.path.clone()),
                        lua: None,
                        warnings: vec![],
                    }
                }
                Ok(None) => continue,
                Ok(Some(loaded)) => return loaded,
            }
        }

        // We didn't find (or were asked to skip) a wezterm.lua file, so
        // update the environment to make it simpler to understand this
        // state.
        std::env::remove_var("WEZTERM_CONFIG_FILE");
        std::env::remove_var("WEZTERM_CONFIG_DIR");

        match Self::try_default_with_overrides(overrides) {
            Err(err) => LoadedConfig {
                config: Err(err),
                file_name: None,
                lua: None,
                warnings: vec![],
            },
            Ok(cfg) => cfg,
        }
    }

    pub fn try_default() -> anyhow::Result<LoadedConfig> {
        use std::collections::BTreeMap;
        use wezterm_dynamic::Value;
        Self::try_default_with_overrides(&Value::Object(BTreeMap::<Value, Value>::default().into()))
    }

    /// As `try_default`, but also apply a per-window overrides object.
    ///
    /// Without this, machines without any wezterm.lua (the common case on a
    /// stock Windows install) threw the overrides away entirely, so runtime
    /// per-window config overrides — e.g. the sidebar auto-hide toggle
    /// button — never reached self.config and appeared to do nothing.
    fn try_default_with_overrides(
        overrides: &wezterm_dynamic::Value,
    ) -> anyhow::Result<LoadedConfig> {
        let (config, warnings) =
            wezterm_dynamic::Error::capture_warnings(|| -> anyhow::Result<Config> {
                Ok(
                    crate::default_config_with_dynamic_overrides_applied(overrides)?
                        .compute_extra_defaults(None),
                )
            });

        Ok(LoadedConfig {
            config: Ok(config?),
            file_name: None,
            lua: Some(make_lua_context(Path::new(""))?),
            warnings,
        })
    }

    fn try_load(
        path_item: &PathPossibility,
        overrides: &wezterm_dynamic::Value,
    ) -> anyhow::Result<Option<LoadedConfig>> {
        let p = path_item.path.as_path();
        log::trace!("consider config: {}", p.display());
        let mut file = match std::fs::File::open(p) {
            Ok(file) => file,
            Err(err) => match err.kind() {
                std::io::ErrorKind::NotFound if !path_item.is_required => return Ok(None),
                _ => anyhow::bail!("Error opening {}: {}", p.display(), err),
            },
        };

        let mut s = String::new();
        file.read_to_string(&mut s)?;
        let lua = make_lua_context(p)?;

        let (config, warnings) =
            wezterm_dynamic::Error::capture_warnings(|| -> anyhow::Result<Config> {
                let cfg: Config;

                let config: mlua::Value = smol::block_on(
                    // Skip a potential BOM that Windows software may have placed in the
                    // file. Note that we can't catch this happening for files that are
                    // imported via the lua require function.
                    lua.load(s.trim_start_matches('\u{FEFF}'))
                        .set_name(p.to_string_lossy())
                        .eval_async(),
                )?;
                let config = Config::apply_overrides_to(&lua, config)?;
                let config = Config::apply_overrides_obj_to(&lua, config, overrides)?;
                cfg = Config::from_lua(config, &lua).with_context(|| {
                    format!(
                        "Error converting lua value returned by script {} to Config struct",
                        p.display()
                    )
                })?;
                cfg.check_consistency()?;

                // Compute but discard the key bindings here so that we raise any
                // problems earlier than we use them.
                let _ = cfg.key_bindings();

                std::env::set_var("WEZTERM_CONFIG_FILE", p);
                if let Some(dir) = p.parent() {
                    std::env::set_var("WEZTERM_CONFIG_DIR", dir);
                }
                Ok(cfg)
            });
        let cfg = config?;

        Ok(Some(LoadedConfig {
            config: Ok(cfg.compute_extra_defaults(Some(p))),
            file_name: Some(p.to_path_buf()),
            lua: Some(lua),
            warnings,
        }))
    }

    /// Evaluate `text` the way the config file at `path` would be, without
    /// adopting the result. The Settings tab calls this on an edited config
    /// before it replaces the file, so a bad edit never reaches disk.
    pub fn check_lua_text(path: &Path, text: &str) -> anyhow::Result<()> {
        let lua = make_lua_context(path)?;
        let (checked, _warnings) =
            wezterm_dynamic::Error::capture_warnings(|| -> anyhow::Result<()> {
                let value: mlua::Value = smol::block_on(
                    lua.load(text.trim_start_matches('\u{FEFF}'))
                        .set_name(path.to_string_lossy())
                        .eval_async(),
                )?;
                let cfg = Config::from_lua(value, &lua)?;
                cfg.check_consistency()?;
                let _ = cfg.key_bindings();
                Ok(())
            });
        checked
    }

    pub(crate) fn apply_overrides_obj_to<'l>(
        lua: &'l mlua::Lua,
        mut config: mlua::Value<'l>,
        overrides: &wezterm_dynamic::Value,
    ) -> anyhow::Result<mlua::Value<'l>> {
        // config may be a table, or it may be a config builder.
        // We'll leave it up to lua to call the appropriate
        // index function as managing that from Rust is a PITA.
        let setter: mlua::Function = lua
            .load(
                r#"
                    return function(config, key, value)
                        config[key] = value;
                        return config;
                    end
                    "#,
            )
            .eval()?;

        match overrides {
            wezterm_dynamic::Value::Object(obj) => {
                for (key, value) in obj {
                    let key = luahelper::dynamic_to_lua_value(lua, key.clone())?;
                    let value = luahelper::dynamic_to_lua_value(lua, value.clone())?;
                    config = setter.call((config, key, value))?;
                }
                Ok(config)
            }
            _ => Ok(config),
        }
    }

    pub(crate) fn apply_overrides_to<'l>(
        lua: &'l mlua::Lua,
        mut config: mlua::Value<'l>,
    ) -> anyhow::Result<mlua::Value<'l>> {
        let overrides = CONFIG_OVERRIDES.lock().unwrap();
        for (key, value) in &*overrides {
            if value == "nil" {
                // Literal nil as the value is the same as not specifying the value.
                // We special case this here as we want to explicitly check for
                // the value evaluating as nil, as can happen in the case where the
                // user specifies something like: `--config term=xterm`.
                // The RHS references a global that doesn't exist and evaluates as
                // nil. We want to raise this as an error.
                continue;
            }
            let literal = value.escape_debug();
            let code = format!(
                r#"
                local wezterm = require 'wezterm';
                local value = {value};
                if value == nil then
                    error("{literal} evaluated as nil. Check for missing quotes or other syntax issues")
                end
                config.{key} = value;
                return config;
                "#,
            );
            let chunk = lua.load(&code);
            let chunk = chunk.set_name(format!("--config {}={}", key, value));
            lua.globals().set("config", config.clone())?;
            log::debug!("Apply {}={} to config", key, value);
            config = chunk.eval()?;
        }
        Ok(config)
    }

    /// Check for logical conflicts in the config
    pub fn check_consistency(&self) -> anyhow::Result<()> {
        self.check_domain_consistency()?;
        Ok(())
    }

    fn check_domain_consistency(&self) -> anyhow::Result<()> {
        let mut domains = HashMap::new();

        let mut check_domain = |name: &str, kind: &str| {
            if let Some(exists) = domains.get(name) {
                anyhow::bail!(
                    "{kind} with name \"{name}\" conflicts with \
                     another existing {exists} with the same name"
                );
            }
            domains.insert(name.to_string(), kind.to_string());
            Ok(())
        };

        for d in &self.unix_domains {
            check_domain(&d.name, "unix domain")?;
        }
        if let Some(domains) = &self.ssh_domains {
            for d in domains {
                check_domain(&d.name, "ssh domain")?;
            }
        }
        for d in &self.exec_domains {
            check_domain(&d.name, "exec domain")?;
        }
        if let Some(domains) = &self.wsl_domains {
            for d in domains {
                check_domain(&d.name, "wsl domain")?;
            }
        }
        for d in &self.tls_clients {
            check_domain(&d.name, "tls domain")?;
        }
        Ok(())
    }

    pub fn default_config() -> Self {
        Self::default().compute_extra_defaults(None)
    }

    pub fn key_bindings(&self) -> KeyTables {
        let mut tables = KeyTables::default();

        for k in &self.keys {
            let (key, mods) = k
                .key
                .key
                .resolve(self.key_map_preference)
                .normalize_shift(k.key.mods);
            tables.default.insert(
                (key, mods),
                KeyTableEntry {
                    action: k.action.clone(),
                },
            );
        }

        for (name, keys) in &self.key_tables {
            let mut table = KeyTable::default();
            for k in keys {
                let (key, mods) = k
                    .key
                    .key
                    .resolve(self.key_map_preference)
                    .normalize_shift(k.key.mods);
                table.insert(
                    (key, mods),
                    KeyTableEntry {
                        action: k.action.clone(),
                    },
                );
            }
            tables.by_name.insert(name.to_string(), table);
        }

        tables
    }

    pub fn mouse_bindings(
        &self,
    ) -> HashMap<(MouseEventTrigger, MouseEventTriggerMods), KeyAssignment> {
        let mut map = HashMap::new();

        for m in &self.mouse_bindings {
            map.insert((m.event.clone(), m.mods), m.action.clone());
        }

        map
    }

    /// In some cases we need to compute expanded values based
    /// on those provided by the user.  This is where we do that.
    pub fn compute_extra_defaults(&self, config_path: Option<&Path>) -> Self {
        let mut cfg = self.clone();

        // Convert any relative font dirs to their config file relative locations
        if let Some(config_dir) = config_path.as_ref().and_then(|p| p.parent()) {
            for font_dir in &mut cfg.font_dirs {
                if !font_dir.is_absolute() {
                    let dir = config_dir.join(&font_dir);
                    *font_dir = dir;
                }
            }

            if let Some(path) = &self.window_background_image {
                if !path.is_absolute() {
                    cfg.window_background_image.replace(config_dir.join(path));
                }
            }
        }

        // Add some reasonable default font rules
        let reduced = self.font.reduce_first_font_to_family();

        let italic = reduced.make_italic();

        let bold = reduced.make_bold();
        let bold_italic = bold.make_italic();

        let half_bright = reduced.make_half_bright();
        let half_bright_italic = half_bright.make_italic();

        cfg.font_rules.push(StyleRule {
            italic: Some(true),
            intensity: Some(wezterm_term::Intensity::Half),
            font: half_bright_italic,
            ..Default::default()
        });

        cfg.font_rules.push(StyleRule {
            italic: Some(false),
            intensity: Some(wezterm_term::Intensity::Half),
            font: half_bright,
            ..Default::default()
        });

        cfg.font_rules.push(StyleRule {
            italic: Some(false),
            intensity: Some(wezterm_term::Intensity::Bold),
            font: bold,
            ..Default::default()
        });

        cfg.font_rules.push(StyleRule {
            italic: Some(true),
            intensity: Some(wezterm_term::Intensity::Bold),
            font: bold_italic,
            ..Default::default()
        });

        cfg.font_rules.push(StyleRule {
            italic: Some(true),
            intensity: Some(wezterm_term::Intensity::Normal),
            font: italic,
            ..Default::default()
        });

        // Load any additional color schemes into the color_schemes map
        cfg.load_color_schemes(&cfg.compute_color_scheme_dirs())
            .ok();

        if let Some(scheme) = cfg.color_scheme.as_ref() {
            match cfg.resolve_color_scheme() {
                None => {
                    log::error!(
                        "Your configuration specifies color_scheme=\"{}\" \
                        but that scheme was not found",
                        scheme
                    );
                }
                Some(p) => {
                    cfg.resolved_palette = p.clone();
                }
            }
        }

        if let Some(colors) = &cfg.colors {
            cfg.resolved_palette = cfg.resolved_palette.overlay_with(colors);
        }

        if let Some(bg) = BackgroundLayer::with_legacy(self) {
            cfg.background.insert(0, bg);
        }

        cfg
    }

    fn compute_color_scheme_dirs(&self) -> Vec<PathBuf> {
        color_scheme_dir_candidates(
            &self.color_scheme_dirs,
            &CONFIG_DIRS,
            crate::portable_exe_dir(),
        )
    }

    fn load_color_schemes(&mut self, paths: &[PathBuf]) -> anyhow::Result<()> {
        fn extract_scheme_name(name: &str) -> Option<&str> {
            if name.ends_with(".toml") {
                let len = name.len();
                Some(&name[..len - 5])
            } else {
                None
            }
        }

        fn load_scheme(path: &Path) -> anyhow::Result<ColorSchemeFile> {
            let s = std::fs::read_to_string(path)?;
            ColorSchemeFile::from_toml_str(&s).context("parsing TOML")
        }

        for colors_dir in paths {
            if let Ok(dir) = std::fs::read_dir(colors_dir) {
                for entry in dir {
                    if let Ok(entry) = entry {
                        if let Some(name) = entry.file_name().to_str() {
                            if let Some(scheme_name) = extract_scheme_name(name) {
                                if self.color_schemes.contains_key(scheme_name) {
                                    // This scheme has already been defined
                                    continue;
                                }

                                let path = entry.path();
                                match load_scheme(&path) {
                                    Ok(scheme) => {
                                        let name = scheme
                                            .metadata
                                            .name
                                            .unwrap_or_else(|| scheme_name.to_string());
                                        log::trace!(
                                            "Loaded color scheme `{}` from {}",
                                            name,
                                            path.display()
                                        );
                                        self.color_schemes.insert(name, scheme.colors);
                                    }
                                    Err(err) => {
                                        log::error!(
                                            "Color scheme in `{}` failed to load: {:#}",
                                            path.display(),
                                            err
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        Ok(())
    }

    pub fn resolve_color_scheme(&self) -> Option<&Palette> {
        let scheme_name = self.color_scheme.as_ref()?;

        if let Some(palette) = self.color_schemes.get(scheme_name) {
            Some(palette)
        } else {
            crate::COLOR_SCHEMES.get(scheme_name)
        }
    }

    pub fn initial_size(&self, dpi: u32, cell_pixel_dims: Option<(usize, usize)>) -> TerminalSize {
        // If we aren't passed the actual values, guess at a plausible
        // default set of pixel dimensions.
        // This is based on "typical" 10 point font at "normal"
        // pixel density.
        // This will get filled in by the gui layer, but there is
        // an edge case where we emit an iTerm image escape in
        // the software update banner through the mux layer before
        // the GUI has had a chance to update the pixel dimensions
        // when running under X11.
        // This is a bit gross.
        let (cell_pixel_width, cell_pixel_height) = cell_pixel_dims.unwrap_or((8, 16));

        TerminalSize {
            rows: self.initial_rows as usize,
            cols: self.initial_cols as usize,
            pixel_width: cell_pixel_width * self.initial_cols as usize,
            pixel_height: cell_pixel_height * self.initial_rows as usize,
            dpi,
        }
    }

    pub fn build_prog(
        &self,
        prog: Option<Vec<&OsStr>>,
        default_prog: Option<&Vec<String>>,
        default_cwd: Option<&PathBuf>,
    ) -> anyhow::Result<CommandBuilder> {
        let mut cmd = match prog {
            Some(args) => {
                let mut args = args.iter();
                let mut cmd = CommandBuilder::new(args.next().expect("executable name"));
                cmd.args(args);
                cmd
            }
            None => {
                if let Some(prog) = default_prog {
                    let mut args = prog.iter();
                    let mut cmd = CommandBuilder::new(args.next().expect("executable name"));
                    cmd.args(args);
                    cmd
                } else {
                    CommandBuilder::new_default_prog()
                }
            }
        };

        self.apply_cmd_defaults(&mut cmd, None, default_cwd);

        Ok(cmd)
    }

    pub fn apply_cmd_defaults(
        &self,
        cmd: &mut CommandBuilder,
        default_prog: Option<&Vec<String>>,
        default_cwd: Option<&PathBuf>,
    ) {
        // Apply `default_cwd` only if `cwd` is not already set, allows `--cwd`
        // option to take precedence
        if let (None, Some(cwd)) = (cmd.get_cwd(), default_cwd) {
            cmd.cwd(cwd);
        }

        if let Some(default_prog) = default_prog {
            if cmd.is_default_prog() {
                cmd.replace_default_prog(default_prog);
            }
        }

        // Augment WSLENV so that TERM related environment propagates
        // across the win32/wsl boundary
        let mut wsl_env = std::env::var("WSLENV").ok();

        // If we are running as an appimage, we will have "$APPIMAGE"
        // and "$APPDIR" set in the wezterm process. These will be
        // propagated to the child processes. Since some apps (including
        // wezterm) use these variables to detect if they are running in
        // an appimage, those child processes will be misconfigured.
        // Ensure that they are unset.
        // https://docs.appimage.org/packaging-guide/environment-variables.html#id2
        cmd.env_remove("APPIMAGE");
        cmd.env_remove("APPDIR");
        cmd.env_remove("OWD");

        let user_configured_no_color = self.set_environment_variables.contains_key("NO_COLOR");

        for (k, v) in &self.set_environment_variables {
            if k == "WSLENV" {
                wsl_env.replace(v.clone());
            } else {
                cmd.env(k, v);
            }
        }

        if wsl_env.is_some() || cfg!(windows) || crate::version::running_under_wsl() {
            let mut wsl_env = wsl_env.unwrap_or_default();
            if !wsl_env.is_empty() {
                wsl_env.push(':');
            }
            wsl_env.push_str("TERM:COLORTERM:TERM_PROGRAM:TERM_PROGRAM_VERSION");
            // Which pane, of which GUI process, a WSL process was started in.
            // The agent herd reads these back from the distro's
            // `/proc/<pid>/environ`: a Linux pid is invisible to the pane's
            // Windows process tree, and without them two agents started in one
            // directory cannot be told apart. The socket also lets
            // `tgzterminal.exe cli` called from inside the distro find the GUI.
            // Passed verbatim (no `/p`): they are compared, not opened, in Linux.
            wsl_env.push_str(":WEZTERM_PANE:WEZTERM_UNIX_SOCKET");
            cmd.env("WSLENV", wsl_env);
        }

        #[cfg(unix)]
        cmd.umask(umask::UmaskSaver::saved_umask());
        cmd.env("TERM", &self.term);
        cmd.env("COLORTERM", "truecolor");
        if !user_configured_no_color {
            cmd.env_remove("NO_COLOR");
        }
        if cmd.get_env("CLICOLOR").is_none() {
            cmd.env("CLICOLOR", "1");
        }
        if cmd.get_env("FORCE_COLOR").is_none() && !user_configured_no_color {
            cmd.env("FORCE_COLOR", "3");
        }
        // TERM_PROGRAM and TERM_PROGRAM_VERSION are an emerging
        // de-facto standard for identifying the terminal.
        cmd.env("TERM_PROGRAM", "WezTerm");
        cmd.env("TERM_PROGRAM_VERSION", crate::wezterm_version());
    }
}

/// On by default so that users are told about releases without having to
/// discover the setting first. The check only fetches release metadata from
/// the GitHub API; nothing is downloaded or installed automatically. See
/// `PRIVACY.md`.
fn default_check_for_updates() -> bool {
    true
}

fn default_pane_select_fg_color() -> RgbaColor {
    SrgbaTuple(0.75, 0.75, 0.75, 1.0).into()
}

fn default_pane_select_bg_color() -> RgbaColor {
    SrgbaTuple(0., 0., 0., 0.5).into()
}

fn default_pane_select_font_size() -> f64 {
    36.0
}

fn default_integrated_title_buttons() -> Vec<IntegratedTitleButton> {
    use IntegratedTitleButton::*;
    vec![Hide, Maximize, Close]
}

fn default_char_select_font_size() -> f64 {
    18.0
}

fn default_char_select_fg_color() -> RgbaColor {
    SrgbaTuple(0.75, 0.75, 0.75, 1.0).into()
}

fn default_char_select_bg_color() -> RgbaColor {
    (0x33, 0x33, 0x33).into()
}

fn default_command_palette_font_size() -> f64 {
    14.0
}

fn default_command_palette_fg_color() -> RgbaColor {
    SrgbaTuple(0.75, 0.75, 0.75, 1.0).into()
}

fn default_command_palette_bg_color() -> RgbaColor {
    (0x33, 0x33, 0x33).into()
}

fn default_swallow_mouse_click_on_window_focus() -> bool {
    cfg!(target_os = "macos")
}

fn default_mux_output_parser_coalesce_delay_ms() -> u64 {
    3
}

fn default_mux_output_parser_buffer_size() -> usize {
    128 * 1024
}

fn default_ratelimit_line_prefetches_per_second() -> u32 {
    50
}

fn default_cursor_blink_rate() -> u64 {
    800
}

fn default_text_blink_rate() -> u64 {
    500
}

fn default_text_blink_rate_rapid() -> u64 {
    250
}

fn default_swap_backspace_and_delete() -> bool {
    // cfg!(target_os = "macos")
    // See: https://github.com/wezterm/wezterm/issues/88
    false
}

fn default_scrollback_lines() -> usize {
    3500
}

const MAX_SCROLLBACK_LINES: usize = 999_999_999;
fn validate_scrollback_lines(value: &usize) -> Result<(), String> {
    if *value > MAX_SCROLLBACK_LINES {
        return Err(format!(
            "Illegal value {value} for scrollback_lines; it must be <= {MAX_SCROLLBACK_LINES}!"
        ));
    }
    Ok(())
}

fn validate_mouse_scroll_factor(value: &f32) -> Result<(), String> {
    if !(value.is_finite() && 0.0 < *value && *value <= 42.0) {
        return Err(format!(
            "Illegal value {value} for mouse_scroll_factor; \
             it must be a finite number between 0.0 (excluded) and 42.0!"
        ));
    }
    Ok(())
}

fn default_initial_rows() -> u16 {
    24
}

fn default_initial_cols() -> u16 {
    80
}

pub fn default_hyperlink_rules() -> Vec<hyperlink::Rule> {
    vec![
        // First handle URLs wrapped with punctuation (i.e. brackets)
        // e.g. [http://foo] (http://foo) <http://foo>
        hyperlink::Rule::with_highlight(r"\((\w+://\S+)\)", "$1", 1).unwrap(),
        hyperlink::Rule::with_highlight(r"\[(\w+://\S+)\]", "$1", 1).unwrap(),
        hyperlink::Rule::with_highlight(r"<(\w+://\S+)>", "$1", 1).unwrap(),
        // Then handle URLs not wrapped in brackets that
        // 1) have a balanced ending parenthesis or
        hyperlink::Rule::new(hyperlink::CLOSING_PARENTHESIS_HYPERLINK_PATTERN, "$0").unwrap(),
        // 2) include terminating _, / or - characters, if any
        hyperlink::Rule::new(hyperlink::GENERIC_HYPERLINK_PATTERN, "$0").unwrap(),
        // implicit mailto link
        hyperlink::Rule::new(r"\b\w+@[\w-]+(\.[\w-]+)+\b", "mailto:$0").unwrap(),
    ]
}

fn default_harfbuzz_features() -> Vec<String> {
    ["kern", "liga", "clig"]
        .iter()
        .map(|&s| s.to_string())
        .collect()
}

fn default_term() -> String {
    "xterm-256color".into()
}

fn default_font_size() -> f64 {
    12.0
}

pub(crate) fn compute_cache_dir() -> anyhow::Result<PathBuf> {
    if let Some(runtime) = dirs_next::cache_dir() {
        return Ok(runtime.join("wezterm"));
    }

    Ok(crate::HOME_DIR.join(".local/share/wezterm"))
}

pub(crate) fn compute_data_dir() -> anyhow::Result<PathBuf> {
    if let Some(runtime) = dirs_next::data_dir() {
        return Ok(runtime.join("wezterm"));
    }

    Ok(crate::HOME_DIR.join(".local/share/wezterm"))
}

pub(crate) fn compute_runtime_dir() -> anyhow::Result<PathBuf> {
    if let Some(runtime) = dirs_next::runtime_dir() {
        return Ok(runtime.join("wezterm"));
    }

    Ok(crate::HOME_DIR.join(".local/share/wezterm"))
}

pub fn pki_dir() -> anyhow::Result<PathBuf> {
    compute_runtime_dir().map(|d| d.join("pki"))
}

pub fn default_read_timeout() -> Duration {
    Duration::from_secs(60)
}

pub fn default_write_timeout() -> Duration {
    Duration::from_secs(60)
}

pub fn default_local_echo_threshold_ms() -> Option<u64> {
    Some(100)
}

fn default_bypass_mouse_reporting_modifiers() -> Modifiers {
    Modifiers::SHIFT
}

fn default_gui_startup_args() -> Vec<String> {
    vec!["start".to_string()]
}

// Coupled with term/src/config.rs:TerminalConfiguration::unicode_version
fn default_unicode_version() -> u8 {
    9
}

fn default_mux_env_remove() -> Vec<String> {
    vec![
        "SSH_AUTH_SOCK".to_string(),
        "SSH_CLIENT".to_string(),
        "SSH_CONNECTION".to_string(),
    ]
}

fn default_anim_fps() -> u8 {
    10
}

fn default_max_fps() -> u64 {
    60
}

fn default_tiling_desktop_environments() -> Vec<String> {
    [
        "X11 LG3D",
        "X11 Qtile",
        "X11 awesome",
        "X11 bspwm",
        "X11 dwm",
        "X11 i3",
        "X11 xmonad",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

fn default_stateless_process_list() -> Vec<String> {
    [
        "bash",
        "sh",
        "zsh",
        "fish",
        "tmux",
        "nu",
        "nu.exe",
        "cmd.exe",
        "pwsh.exe",
        "powershell.exe",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

fn default_status_update_interval() -> u64 {
    1_000
}

fn default_num_alphabet() -> String {
    // Note: vi motion keys are intentionally excluded from this alphabet
    "1234567890abcdefghilmnopqrstuvwxyz".to_string()
}

fn default_alphabet() -> String {
    "asdfqwerzxcvjklmiuopghtybn".to_string()
}

fn default_word_boundary() -> String {
    " \t\n{[}]()\"'`".to_string()
}

fn default_enq_answerback() -> String {
    "".to_string()
}

fn default_tab_max_width() -> usize {
    16
}

/// Calibrated for a 2x display, where it is used verbatim; halved on 1x.
///
/// The floor is set by the shared bottom row: at a 14px cell, "Worktree" needs
/// `144 + 16 * cell_width = 368px` before its half of the row can hold the full
/// word. 400 leaves headroom for wider monospace faces (the label still fits at
/// a 16px cell) instead of dropping straight to the "Wt" rung.
fn default_sidebar_width_px() -> usize {
    400
}

fn default_sidebar_collapsed_width_px() -> usize {
    48
}

fn default_sidebar_tab_metadata() -> Vec<SidebarTabMetadata> {
    vec![
        SidebarTabMetadata::GitBranch,
        SidebarTabMetadata::WorkingDirectory,
    ]
}

fn default_file_browser_list_command() -> Vec<String> {
    vec![
        "find".to_string(),
        ".".to_string(),
        "-maxdepth".to_string(),
        "3".to_string(),
        "-type".to_string(),
        "f".to_string(),
    ]
}

fn default_file_browser_split_size_percent() -> u8 {
    30
}

fn default_file_browser_width_px() -> usize {
    560
}

fn default_agent_telemetry_fields() -> Vec<AgentTelemetryField> {
    vec![
        AgentTelemetryField::Kind,
        AgentTelemetryField::Model,
        AgentTelemetryField::Status,
        AgentTelemetryField::InputTokens,
        AgentTelemetryField::OutputTokens,
        AgentTelemetryField::EstimatedCost,
    ]
}

fn default_agent_copy_scrollback_lines() -> usize {
    // Above the default `scrollback_lines` (3500), so a copy action reaches
    // everything the pane still remembers: `agent_transcript_start` clamps the
    // window to the top of the scrollback, so a cap larger than the buffer
    // simply means "the whole buffer".
    20_000
}

fn default_rich_input_history_limit() -> usize {
    100
}

fn default_rich_input_dock_rows() -> usize {
    3
}

fn default_diff_panel_width_px() -> usize {
    840
}

fn default_diff_panel_snap_px() -> usize {
    56
}

fn default_diff_panel_refresh_ms() -> u64 {
    2000
}

fn default_diff_panel_max_file_bytes() -> usize {
    1024 * 1024
}

fn default_diff_panel_snapshot_max_files() -> usize {
    5000
}

fn default_diff_panel_nested_max_depth() -> usize {
    3
}

fn default_diff_panel_nested_max_roots() -> usize {
    64
}

fn default_update_interval() -> u64 {
    86400
}

#[cfg(test)]
mod portable_tests {
    use super::*;

    fn candidate_paths(portable: Option<&Path>) -> Vec<PathBuf> {
        let home = PathBuf::from("/home/me");
        let dirs = vec![PathBuf::from("/home/me/.config/wezterm")];
        config_file_candidates(&home, &dirs, portable)
            .into_iter()
            .map(|p| p.path)
            .collect()
    }

    #[test]
    fn exe_dir_config_wins_only_in_portable_mode() {
        let exe = PathBuf::from("/apps/tgzterminal");

        let portable = candidate_paths(Some(&exe));
        assert_eq!(portable[0], exe.join("wezterm.lua"));

        // Installed: the program directory is not consulted at all, so a file
        // dropped there cannot override anyone's config.
        let installed = candidate_paths(None);
        assert!(
            !installed.iter().any(|p| p.starts_with(&exe)),
            "installed builds must not read config next to the executable"
        );
        assert_eq!(installed[0], PathBuf::from("/home/me/.wezterm.lua"));
    }

    #[test]
    fn home_config_still_precedes_the_xdg_dirs() {
        // Pre-existing order, locked so the refactor cannot quietly flip it.
        let paths = candidate_paths(None);
        assert_eq!(
            paths,
            vec![
                PathBuf::from("/home/me/.wezterm.lua"),
                PathBuf::from("/home/me/.config/wezterm/wezterm.lua"),
            ]
        );
    }

    #[test]
    fn color_scheme_dirs_prefer_the_exe_dir_only_in_portable_mode() {
        let configured = vec![PathBuf::from("/my/schemes")];
        let dirs = vec![PathBuf::from("/home/me/.config/wezterm")];
        let exe = PathBuf::from("/apps/tgzterminal");

        let portable = color_scheme_dir_candidates(&configured, &dirs, Some(&exe));
        assert_eq!(portable[0], exe.join("colors"));
        // Explicitly configured dirs still outrank the config dirs.
        assert_eq!(portable[1], PathBuf::from("/my/schemes"));

        let installed = color_scheme_dir_candidates(&configured, &dirs, None);
        assert_eq!(
            installed,
            vec![
                PathBuf::from("/my/schemes"),
                PathBuf::from("/home/me/.config/wezterm/colors"),
            ]
        );
    }

    #[test]
    fn the_portable_marker_must_be_a_file() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!crate::portable_marker_present(Some(dir.path())));

        // A *directory* named `.portable` does not count: that would let an
        // unrelated folder flip the mode by accident.
        std::fs::create_dir(dir.path().join(crate::PORTABLE_MARKER)).unwrap();
        assert!(!crate::portable_marker_present(Some(dir.path())));

        std::fs::remove_dir(dir.path().join(crate::PORTABLE_MARKER)).unwrap();
        std::fs::write(dir.path().join(crate::PORTABLE_MARKER), "").unwrap();
        assert!(crate::portable_marker_present(Some(dir.path())));
    }

    #[test]
    fn no_exe_dir_is_never_portable() {
        assert!(!crate::portable_marker_present(None));
    }
}

#[cfg(test)]
mod agent_ui_tests {
    use super::*;
    // `SshTransport` lives in the ssh module and is only re-exported at the
    // crate root, so `use super::*` does not bring it into scope.
    use crate::SshTransport;

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| item.to_string()).collect()
    }

    #[test]
    fn agent_section_defaults_match_the_sidebar_config() {
        let section = Config::default_config().agent_ui.section;

        assert!(section.enabled);
        assert_eq!(section.refresh_ms, 500);
        assert!(section.show_activity);
        assert!(section.show_tokens);
        assert!(section.show_quota);
        assert!(section.claude_usage_relay);
    }

    /// Worktree launch, port chips and PR status are on out of the box;
    /// shell restore and auto-continue, which act on their own, are opt-in.
    #[test]
    fn new_feature_switches_default_as_documented() {
        let config = Config::default_config();
        let launcher = &config.agent_ui.launcher;
        assert!(launcher.worktree.enabled);
        assert_eq!(launcher.worktree.root, None);
        assert_eq!(launcher.worktree.branch_prefix, "agent/");
        assert!(!launcher.restore_shells);
        assert!(!config.agent_ui.auto_continue);
        assert!(config.sidebar_show_ports);
        assert!(config.sidebar_show_pr_status);
    }

    /// Secure Keyboard Entry engages on password prompts unless the user
    /// opts out, matching Ghostty's `macos-auto-secure-input` default.
    #[test]
    fn secure_keyboard_entry_auto_is_on_by_default() {
        assert!(Config::default_config().macos_secure_keyboard_entry_auto);
    }

    /// The plain-pane Copy strip is on by default, and lives in its own table.
    ///
    /// The second half matters as much as the first: `pane_toolbelt` is
    /// deliberately *not* under `agent_ui`, so switching agent awareness off
    /// must leave the shell copy affordance alone.
    #[test]
    fn pane_toolbelt_defaults_to_shell_copy_enabled() {
        let config = Config::default_config();

        assert!(config.pane_toolbelt.shell_copy);

        // The new table must not have disturbed the agent surfaces it sits next to.
        assert!(config.agent_ui.enabled);
        assert!(config.agent_ui.show_pane_toolbelt);
        assert_eq!(config.agent_ui.copy_scrollback_lines, 20_000);
    }

    /// Masking is on out of the box: a token on screen is the leak it exists
    /// to prevent. `enabled = false` opts out. The plain Copy actions stay
    /// unredacted so the copy menu can offer its "(no secrets)" rows.
    #[test]
    fn secret_masking_defaults_to_on() {
        let config = Config::default_config();

        assert!(config.secret_masking.enabled);
        assert!(config.secret_masking.mask_on_screen);
        assert!(!config.secret_masking.redact_copy_actions);
        assert!(config.secret_masking.reveal_on_hover);
        assert!(config.secret_masking.builtin_patterns);
        assert!(config.secret_masking.patterns.is_empty());
    }

    #[test]
    fn agent_ui_defaults_to_passive_surfaces_enabled() {
        let config = Config::default_config();

        assert!(config.agent_ui.enabled);
        assert!(config.agent_ui.show_sidebar_badges);
        assert!(config.agent_ui.show_pane_toolbelt);
        assert!(!config.agent_ui.enable_control_actions);
        assert!(config.agent_ui.show_stop);
        assert!(config.agent_ui.detect_processes);
        assert_eq!(config.agent_ui.copy_scrollback_lines, 20_000);
        assert!(!config.agent_ui.waiting_notification);
        assert_eq!(config.agent_ui.toolbelt_position, PaneToolbeltPosition::Top);
        for adapter in [
            "claude",
            "codex",
            "gemini",
            "opencode",
            "copilot",
            "cursor",
            "amp",
            "antigravity",
        ] {
            assert!(config.agent_ui.adapters[adapter].enabled);
        }
        assert!(config.sidebar_auto_hide);
        assert!(config.sidebar_scroll_bar);
        assert!(config.enable_scroll_bar);
        assert!(config
            .agent_ui
            .adapters
            .get("codex")
            .unwrap()
            .process_names
            .iter()
            .any(|name| name == "codex"));
        assert!(config
            .agent_ui
            .adapters
            .get("claude")
            .unwrap()
            .title_patterns
            .iter()
            .any(|pattern| pattern == "claude code"));
        assert!(config
            .agent_ui
            .adapters
            .get("claude")
            .unwrap()
            .strip_patterns
            .iter()
            .any(|pattern| pattern == "auto mode"));
    }

    #[test]
    fn waiting_patterns_are_empty_except_for_gemini_opencode_antigravity() {
        let adapters = default_agent_adapters();
        for name in ["claude", "codex", "copilot", "cursor", "amp"] {
            assert!(
                adapters[name].waiting_patterns.is_empty(),
                "expected {name} to have no waiting_patterns"
            );
            assert!(
                !adapters[name].waiting_when_quiet,
                "expected {name} to not wait when quiet"
            );
        }
    }

    #[test]
    fn opencode_detects_118_busy_and_permission_dialogs() {
        let adapters = default_agent_adapters();
        let opencode = &adapters["opencode"];
        // OpenCode 1.18's busy footer prints `Working...`; the older
        // `esc to interrupt` footer stays for pre-1.18 builds.
        assert!(opencode
            .running_patterns
            .iter()
            .any(|pattern| pattern == "working..."));
        assert!(opencode
            .running_patterns
            .iter()
            .any(|pattern| pattern == "esc to interrupt"));
        // The permission dialog is the only textual in-session waiting state.
        assert!(opencode
            .waiting_patterns
            .iter()
            .any(|pattern| pattern == "permission required"));
        // The idle input box renders no glyph or placeholder, so a quiet
        // OpenCode pane is waiting by construction.
        assert!(opencode.waiting_when_quiet);
    }

    #[test]
    fn antigravity_patterns_match_agy_footers() {
        let adapters = default_agent_adapters();
        let antigravity = &adapters["antigravity"];
        // agy's processing footer is `esc to cancel`, not `interrupt`.
        assert!(antigravity
            .running_patterns
            .iter()
            .any(|pattern| pattern == "esc to cancel"));
        assert!(antigravity
            .running_patterns
            .iter()
            .any(|pattern| pattern == "esc to interrupt generation."));
        // The idle footer; flips to `esc to cancel` while busy.
        assert!(antigravity
            .waiting_patterns
            .iter()
            .any(|pattern| pattern == "? for shortcuts"));
        assert!(!antigravity.waiting_when_quiet);
    }

    #[test]
    fn gemini_waiting_patterns_include_type_your_message() {
        let adapters = default_agent_adapters();
        assert!(adapters["gemini"]
            .waiting_patterns
            .iter()
            .any(|pattern| pattern == "type your message"));
    }

    #[test]
    fn gemini_and_antigravity_now_have_detail_paths() {
        let adapters = default_agent_adapters();
        assert!(adapters["gemini"].detail_paths.is_some());
        assert!(adapters["antigravity"].detail_paths.is_some());
    }

    #[test]
    fn unverified_adapters_have_no_resume_command() {
        let adapters = default_agent_adapters();
        for name in ["gemini", "antigravity", "cursor", "amp"] {
            assert!(
                adapters[name].resume_command.is_none(),
                "expected {name} to have no resume_command"
            );
        }
    }

    #[test]
    fn agent_launcher_defaults_to_active_pane_cwd() {
        let launcher = Config::default_config().agent_ui.launcher;

        assert!(launcher.enabled);
        assert_eq!(launcher.default_adapter.as_deref(), Some("claude"));
        assert_eq!(launcher.cwd, AgentLauncherCwd::ActivePane);
        assert_eq!(
            launcher.project_markers,
            strings(&[".git", ".hg", ".svn", ".jj"])
        );
    }

    #[test]
    fn agent_launcher_defaults_to_a_local_split() {
        // The agent is meant to sit beside the shell it was started from, and
        // to run on this machine even when that shell is an SSH session.
        let launcher = Config::default_config().agent_ui.launcher;

        assert_eq!(launcher.open_in, AgentLaunchTarget::SplitPane);
        assert_eq!(launcher.remote_behavior, AgentRemoteBehavior::ForceLocal);
        assert_eq!(launcher.split_direction, AgentSplitDirection::Horizontal);
        assert_eq!(launcher.split_size_percent, 50);
        assert_eq!(launcher.tile, AgentTilePolicy::SplitLargest);
        assert_eq!(launcher.max_panes_per_tab, 4);
    }

    #[test]
    fn agent_launch_target_round_trips_through_dynamic() {
        for value in [
            AgentLaunchTarget::NewTab,
            AgentLaunchTarget::SplitPane,
            AgentLaunchTarget::Zoomed,
        ] {
            let dynamic = value.to_dynamic();
            assert_eq!(
                AgentLaunchTarget::from_dynamic(&dynamic, Default::default()).unwrap(),
                value
            );
        }
    }

    #[test]
    fn agent_tile_policy_round_trips_through_dynamic() {
        for value in [AgentTilePolicy::SplitLargest, AgentTilePolicy::ActivePane] {
            let dynamic = value.to_dynamic();
            assert_eq!(
                AgentTilePolicy::from_dynamic(&dynamic, Default::default()).unwrap(),
                value
            );
        }
    }

    #[test]
    fn agent_remote_behavior_round_trips_through_dynamic() {
        for value in [
            AgentRemoteBehavior::ForceLocal,
            AgentRemoteBehavior::FollowPane,
        ] {
            let dynamic = value.to_dynamic();
            assert_eq!(
                AgentRemoteBehavior::from_dynamic(&dynamic, Default::default()).unwrap(),
                value
            );
        }
    }

    #[test]
    fn agent_split_direction_round_trips_through_dynamic() {
        for value in [
            AgentSplitDirection::Horizontal,
            AgentSplitDirection::Vertical,
        ] {
            let dynamic = value.to_dynamic();
            assert_eq!(
                AgentSplitDirection::from_dynamic(&dynamic, Default::default()).unwrap(),
                value
            );
        }
    }

    #[test]
    fn every_built_in_adapter_has_a_launch_command() {
        let adapters = default_agent_adapters();

        for id in [
            "claude",
            "codex",
            "gemini",
            "opencode",
            "copilot",
            "cursor",
            "amp",
            "antigravity",
        ] {
            let argv = adapters[id]
                .launch_command
                .as_ref()
                .unwrap_or_else(|| panic!("{id} has no launch_command"));
            assert!(!argv.is_empty(), "{} launch_command is empty", id);
            assert!(
                !argv[0].trim().is_empty(),
                "{} launch_command has a blank program",
                id
            );
        }

        // The Cursor CLI agent is `cursor-agent`; plain `cursor` opens the
        // GUI editor and must not be used as the launch program.
        assert_eq!(
            adapters["cursor"].launch_command,
            Some(strings(&["cursor-agent"]))
        );
    }

    #[test]
    fn agent_ui_defaults_include_detection_and_pulse_keys() {
        let agent_ui = Config::default_config().agent_ui;

        assert_eq!(agent_ui.visible_identity_signals, 2);
        assert!(agent_ui.trust_visible_evidence);
        assert!(agent_ui.pulse_working_dot);
        assert_eq!(agent_ui.pulse_period_ms, 1600);
        // Not pinned to RedBlue: a build compiled with a brand palette defaults
        // to `Brand` instead, which is the whole point of the flavour layer.
        // `flavor_defaults_track_the_build` is what asserts *which* one applies.
        assert_eq!(agent_ui.ring_colors, AgentRingColors::default());
    }

    #[test]
    fn agent_ring_color_presets_map_to_their_design_hexes() {
        assert_eq!(
            AgentRingColors::RedBlue.stops(),
            ((0xff, 0x6b, 0x6b), (0x58, 0xa6, 0xff))
        );
        assert_eq!(
            AgentRingColors::OrangeCyan.stops(),
            ((0xff, 0x8a, 0x3d), (0x35, 0xd6, 0xd6))
        );
        assert_eq!(
            AgentRingColors::TanSage.stops(),
            ((0xa9, 0x7f, 0x5c), (0x7d, 0x90, 0x60))
        );
        assert_eq!(
            AgentRingColors::BrownSlate.stops(),
            ((0x6e, 0x61, 0x47), (0x4a, 0x64, 0x70))
        );
    }

    #[test]
    fn agent_ring_settled_stop_is_the_cool_end_at_55_percent() {
        // The tan/sage pair's settled hairline used to be the hardcoded
        // #454f35; deriving it must reproduce that value exactly.
        assert_eq!(AgentRingColors::TanSage.settled_stop(), (0x45, 0x4f, 0x35));
        for preset in [
            AgentRingColors::RedBlue,
            AgentRingColors::OrangeCyan,
            AgentRingColors::TanSage,
            AgentRingColors::BrownSlate,
        ] {
            let (_, (r, g, b)) = preset.stops();
            let (dr, dg, db) = preset.settled_stop();
            assert_eq!(
                (dr, dg, db),
                (
                    (r as f32 * 0.55).round() as u8,
                    (g as f32 * 0.55).round() as u8,
                    (b as f32 * 0.55).round() as u8
                )
            );
        }
    }

    #[test]
    fn agent_animations_default_to_the_state_carrying_ones_and_no_colour_overrides() {
        let agent_ui = Config::default_config().agent_ui;

        // The table is absent by default; that absence is load-bearing for the
        // `pulse_working_dot` back-compat rule, so it must not be defaulted to
        // `Some(..)` for convenience.
        assert!(agent_ui.animations.is_none());

        let anim = agent_ui.resolved_animations();
        assert!(anim.enabled);
        assert!(anim.unfocused);
        assert!(anim.working_ring);
        assert!(anim.resolve_ripple);
        assert!(anim.waiting_glow);
        assert!(anim.agent_enter);
        assert!(anim.follow_reduce_motion);
        // Motion that says nothing the ring does not is off unless asked for.
        assert!(!anim.rail_breathe);
        assert!(!anim.dot_pulse);
        assert_eq!(anim.colors, AgentAnimationColors::default());
        assert!(anim.colors.ring_a.is_none());
        assert!(anim.colors.resolve.is_none());
    }

    #[test]
    fn resume_menu_window_defaults_to_claude_retention() {
        let launcher = Config::default_config().agent_ui.launcher;

        assert_eq!(launcher.resume_menu_max_age_days, 30);
        assert_eq!(launcher.resume_menu_sessions, 1000);
    }

    /// `agent_ui = { launcher = { resume_menu_max_age_days = 14 } }` in Lua.
    #[test]
    fn resume_menu_max_age_days_is_settable_from_lua() {
        use wezterm_dynamic::{FromDynamic, Value};

        let mut table = std::collections::BTreeMap::new();
        table.insert(
            Value::String("resume_menu_max_age_days".to_string()),
            // Lua integers arrive as I64 (`luahelper::lua_value_to_dynamic_impl`).
            Value::I64(14),
        );
        let launcher =
            AgentLauncherConfig::from_dynamic(&Value::Object(table.into()), Default::default())
                .unwrap();
        assert_eq!(launcher.resume_menu_max_age_days, 14);
        // Naming one key must not reset its neighbour.
        assert_eq!(
            launcher.resume_menu_sessions,
            default_resume_menu_sessions()
        );

        let launcher = AgentLauncherConfig::from_dynamic(
            &Value::Object(std::collections::BTreeMap::<Value, Value>::new().into()),
            Default::default(),
        )
        .unwrap();
        assert_eq!(launcher.resume_menu_max_age_days, 30);
    }

    #[test]
    fn deprecated_file_browser_list_command_still_loads() {
        use wezterm_dynamic::{FromDynamic, Value};

        let mut table = std::collections::BTreeMap::new();
        table.insert(
            Value::String("list_command".to_string()),
            Value::Array(vec![Value::String("fd".to_string())].into()),
        );
        // A config written before the key went dead must keep loading.
        let browser =
            FileBrowserConfig::from_dynamic(&Value::Object(table.into()), Default::default());
        assert!(browser.is_ok());
    }

    #[test]
    fn agent_animations_table_fields_are_all_optional_in_lua() {
        use wezterm_dynamic::{FromDynamic, Value};

        // Every field carries a `#[dynamic(default = ..)]`, so naming one must
        // not force the user to name the rest.
        let mut table = std::collections::BTreeMap::new();
        table.insert(Value::String("rail_breathe".to_string()), Value::Bool(true));
        let anim =
            AgentAnimationsConfig::from_dynamic(&Value::Object(table.into()), Default::default())
                .unwrap();

        assert!(anim.rail_breathe);
        assert!(anim.enabled);
        assert!(anim.working_ring);
        assert!(anim.follow_reduce_motion);
        assert!(!anim.dot_pulse);
        assert_eq!(anim.colors, AgentAnimationColors::default());
    }

    #[test]
    fn agent_animation_colors_accept_hex_and_named_colours() {
        use wezterm_dynamic::{FromDynamic, Value};

        let mut table = std::collections::BTreeMap::new();
        table.insert(
            Value::String("ring_a".to_string()),
            Value::String("#ff6b6b".to_string()),
        );
        table.insert(
            Value::String("waiting_glow".to_string()),
            Value::String("rebeccapurple".to_string()),
        );
        let colors =
            AgentAnimationColors::from_dynamic(&Value::Object(table.into()), Default::default())
                .unwrap();

        assert_eq!(colors.ring_a, Some(RgbaColor::from((0xff, 0x6b, 0x6b))));
        assert_eq!(
            colors.waiting_glow,
            Some(RgbaColor::from((0x66, 0x33, 0x99)))
        );
        // Unnamed entries stay unset so the preset keeps supplying them.
        assert!(colors.ring_b.is_none());
        assert!(colors.resolve.is_none());
        assert!(colors.dot_pulse.is_none());
    }

    #[test]
    fn pulse_working_dot_keeps_its_master_switch_meaning_only_without_the_table() {
        // Historic config: the key was documented as the dot pulse but shipped
        // as the kill switch for every sidebar animation. Turning it off must
        // still turn everything off for people who already did that.
        let legacy = AgentUiConfig {
            pulse_working_dot: false,
            ..AgentUiConfig::default()
        };
        assert!(legacy.legacy_animation_kill_switch());

        // Writing the table — even an empty one — opts into the new model,
        // where `animations.enabled` is the only master switch.
        let opted_in = AgentUiConfig {
            pulse_working_dot: false,
            animations: Some(AgentAnimationsConfig::default()),
            ..AgentUiConfig::default()
        };
        assert!(!opted_in.legacy_animation_kill_switch());

        // Left alone, the key gates nothing at all.
        assert!(!AgentUiConfig::default().legacy_animation_kill_switch());
        assert!(!AgentUiConfig {
            animations: Some(AgentAnimationsConfig::default()),
            ..AgentUiConfig::default()
        }
        .legacy_animation_kill_switch());
    }

    #[test]
    fn agent_ring_colors_parse_from_lua_variant_names() {
        use wezterm_dynamic::{FromDynamic, Value};

        assert_eq!(
            AgentRingColors::from_dynamic(
                &Value::String("BrownSlate".to_string()),
                Default::default()
            )
            .unwrap(),
            AgentRingColors::BrownSlate
        );

        assert_eq!(
            AgentRingColors::from_dynamic(&Value::String("Brand".to_string()), Default::default())
                .unwrap(),
            AgentRingColors::Brand
        );
    }

    /// The brand preset carries whatever palette the build was compiled with, in
    /// the warm-first order every other preset uses, and stays coherent when only
    /// part of the palette is configured.
    #[test]
    fn brand_ring_preset_uses_the_compiled_palette() {
        let (warm, cool) = AgentRingColors::Brand.stops();
        assert_eq!(cool, crate::brand::accent());
        match crate::brand::ATTENTION {
            Some(c) => assert_eq!(warm, c),
            None => assert_eq!(warm, AgentRingColors::RedBlue.warm_stop()),
        }

        // Settled hairline is the same 55% rule as the built-in presets.
        let (r, g, b) = cool;
        assert_eq!(
            AgentRingColors::Brand.settled_stop(),
            (dim_srgb(r), dim_srgb(g), dim_srgb(b))
        );
    }

    /// The flavour only ever moves *defaults*; a stock build must be bit-for-bit
    /// the chrome it always had.
    #[test]
    fn flavor_defaults_track_the_build() {
        if crate::brand::has_palette() {
            assert_eq!(SidebarTheme::default(), SidebarTheme::Brand);
            assert_eq!(AgentRingColors::default(), AgentRingColors::Brand);
        } else {
            assert_eq!(SidebarTheme::default(), SidebarTheme::Auto);
            assert_eq!(AgentRingColors::default(), AgentRingColors::RedBlue);
        }
    }

    /// Both variants have to exist in *every* build, so a stock config can opt
    /// into brand chrome and a branded build can opt out.
    #[test]
    fn brand_variants_are_selectable_from_lua_in_any_build() {
        use wezterm_dynamic::{FromDynamic, Value};

        assert_eq!(
            SidebarTheme::from_dynamic(&Value::String("Brand".to_string()), Default::default())
                .unwrap(),
            SidebarTheme::Brand
        );
        assert_eq!(
            SidebarTheme::from_dynamic(&Value::String("Auto".to_string()), Default::default())
                .unwrap(),
            SidebarTheme::Auto
        );
    }

    #[test]
    fn sidebar_width_defaults_clear_every_layout_threshold() {
        let config = Config::default_config();

        // 400 is the arithmetic floor for a full "Worktree" at a 14px cell plus
        // headroom for wider faces; the thresholds below gate whole rows.
        assert_eq!(config.sidebar_width_px, 400);
        assert_eq!(config.sidebar_collapsed_width_px, 48);
        assert!(
            config.sidebar_width_px > 180,
            "the Worktree/agent row is not drawn at or below 180px"
        );
        assert!(
            config.sidebar_width_px > 96,
            "the search row is not drawn at or below 96px"
        );
        // Must also survive being halved on a 1x display and still keep the row.
        assert!(config.sidebar_width_px / 2 > 180);
    }

    #[test]
    fn visible_patterns_never_contain_a_bare_brand_token() {
        // A single short brand word matches ordinary output (man pages, source,
        // package names), which is what badged plain shells as agents. Brand
        // tokens belong in `title_patterns`; visible patterns must be phrases.
        for (id, adapter) in default_agent_adapters() {
            for pattern in &adapter.visible_patterns {
                if pattern.starts_with("re:") {
                    continue;
                }
                assert!(
                    pattern.contains(char::is_whitespace)
                        || pattern.contains('-')
                        || pattern.chars().count() >= 7,
                    "{id}: visible pattern {pattern:?} is a bare brand token"
                );
            }
        }
    }

    #[test]
    fn claude_is_identifiable_by_its_own_chrome() {
        let claude = &default_agent_adapters()["claude"];

        // Claude Code runs as `node` and titles its pane with the current task,
        // so its footer is the only durable identity signal it has.
        assert!(claude
            .running_patterns
            .iter()
            .any(|pattern| pattern == "esc to interrupt"));
        assert!(claude
            .chrome_patterns
            .iter()
            .any(|pattern| pattern == "? for shortcuts"));
        assert!(claude
            .chrome_patterns
            .iter()
            .any(|pattern| pattern.starts_with("re:")));
    }

    #[test]
    fn chrome_patterns_are_never_short_generic_fragments() {
        // Guards the exact mistake of promoting `strip_patterns` entries such as
        // "ctx:" or "tokens" into identity evidence.
        for (id, adapter) in default_agent_adapters() {
            for pattern in &adapter.chrome_patterns {
                if pattern.starts_with("re:") {
                    continue;
                }
                assert!(
                    pattern.chars().count() >= 8,
                    "{id}: chrome pattern {pattern:?} is too generic to identify an adapter"
                );
            }
        }
    }

    #[test]
    fn strip_patterns_survive_the_identity_split() {
        // Transcript-chrome removal keeps every entry it had; the identity work
        // was added alongside it, not carved out of it.
        let claude = &default_agent_adapters()["claude"];
        for expected in [
            "auto mode",
            "shift+tab",
            "ctx:",
            "% left",
            "tokens used",
            "model:",
            "cwd:",
            "welcome to claude",
        ] {
            assert!(
                claude.strip_patterns.iter().any(|p| p == expected),
                "claude strip_patterns lost {expected:?}"
            );
        }
    }

    #[test]
    fn partial_adapter_config_leaves_the_new_pattern_lists_empty() {
        // The merge in the GUI layer substitutes built-ins for empty lists, the
        // same way it does for the resume/attach templates.
        let user = AgentAdapterConfig {
            enabled: true,
            ..AgentAdapterConfig::default()
        };

        assert!(user.running_patterns.is_empty());
        assert!(user.chrome_patterns.is_empty());
    }

    #[test]
    fn launch_command_survives_a_partial_user_adapter_table() {
        // A user table that only flips `enabled` must not drop the built-in
        // launch command, mirroring how resume/attach templates merge.
        let user: AgentAdapterConfig = AgentAdapterConfig {
            enabled: true,
            ..AgentAdapterConfig::default()
        };

        assert_eq!(user.launch_command, None);
        let merged = user
            .launch_command
            .clone()
            .or_else(|| default_agent_adapters()["claude"].launch_command.clone());
        assert_eq!(merged, Some(strings(&["claude"])));
    }

    #[test]
    fn agent_launcher_domain_defaults_prefer_wsl_only_on_windows() {
        let launcher = Config::default_config().agent_ui.launcher;

        assert_eq!(launcher.domain, None);
        // Agent CLIs on Windows generally live inside a distro, so WSL is the
        // sensible default there and nowhere else.
        assert_eq!(launcher.prefer_wsl, cfg!(windows));
    }

    #[test]
    fn adapters_have_no_launch_domain_by_default() {
        // An unset launch_domain is what lets agent_ui.launcher.domain apply
        // to every adapter; a built-in default here would shadow it.
        for (id, adapter) in default_agent_adapters() {
            assert_eq!(adapter.launch_domain, None, "{} has a launch_domain", id);
        }
    }

    #[test]
    fn new_tab_menu_defaults_to_everything_shown() {
        let menu = Config::default_config().new_tab_menu;

        assert!(menu.enabled);
        assert!(menu.show_domains);
        assert!(menu.show_shells);
        assert!(menu.show_launch_menu);
    }

    #[test]
    fn tab_close_context_menu_defaults_on() {
        let config = Config::default_config();
        assert!(config.tab_close_context_menu);
    }

    #[test]
    fn ssh_transport_round_trips_through_dynamic() {
        use wezterm_dynamic::{FromDynamic, ToDynamic};

        for value in [
            SshTransport::WezTerm,
            SshTransport::Ssh,
            SshTransport::Mosh,
            SshTransport::Et,
            SshTransport::Custom,
        ] {
            let dynamic = value.to_dynamic();
            assert_eq!(
                SshTransport::from_dynamic(&dynamic, Default::default()).unwrap(),
                value
            );
        }
    }

    #[test]
    fn ssh_domain_defaults_to_wezterm_transport_with_empty_extra_args() {
        let domain = SshDomain::default();
        assert_eq!(domain.transport, SshTransport::WezTerm);
        assert!(domain.extra_args.is_empty());
        assert!(domain.custom_command.is_empty());
    }

    #[test]
    fn ssh_transport_binary_name_is_none_for_mux_paths() {
        assert_eq!(SshTransport::WezTerm.binary_name(), None);
        assert_eq!(SshTransport::Ssh.binary_name(), None);
        assert_eq!(SshTransport::Mosh.binary_name(), Some("mosh"));
        assert_eq!(SshTransport::Et.binary_name(), Some("et"));
        // Custom's binary is whatever the user put in `custom_command`; no
        // fixed name to probe against.
        assert_eq!(SshTransport::Custom.binary_name(), None);
    }

    #[test]
    fn agent_launcher_cwd_round_trips_through_dynamic() {
        use wezterm_dynamic::{FromDynamic, ToDynamic};

        for value in [AgentLauncherCwd::ActivePane, AgentLauncherCwd::ProjectRoot] {
            let dynamic = value.to_dynamic();
            assert_eq!(
                AgentLauncherCwd::from_dynamic(&dynamic, Default::default()).unwrap(),
                value
            );
        }
    }

    #[test]
    fn diff_panel_defaults_to_a_wrapping_panel_on_the_right() {
        let config = Config::default_config();

        assert!(config.diff_panel.enabled);
        assert_eq!(config.diff_panel.position, DiffPanelPosition::Right);
        assert_eq!(config.diff_panel.raised_mode, DiffPanelRaisedMode::Wrap);
        assert_eq!(config.diff_panel.width_px, 840);
        assert_eq!(config.diff_panel.nested_max_depth, 3);
        assert_eq!(config.diff_panel.nested_max_roots, 64);
        assert!(config.diff_panel.trusted_repos.is_empty());
        assert!(!config.diff_panel.avoid_input);
        assert_eq!(config.diff_panel.long_lines, DiffPanelLongLines::Wrap);
    }

    #[test]
    fn tower_is_off_by_default() {
        assert!(!Config::default_config().tower.enabled);
    }

    #[test]
    fn file_browser_defaults_to_the_panel_with_vim() {
        let config = Config::default_config();

        assert_eq!(config.file_browser.ui, FileBrowserUi::Panel);
        assert_eq!(
            config.file_browser.editor_placement,
            FileBrowserEditorPlacement::Split
        );
        assert!(config.file_browser.reuse_editor_pane);
        assert_eq!(config.file_browser.editor_command, None);
        assert_eq!(config.file_browser.width_px, 560);
        assert!(config.file_browser.show_hidden);
        assert!(config.file_browser.respect_gitignore);
    }

    #[test]
    fn rich_input_defaults_off_and_agent_gated() {
        let config = Config::default_config();

        assert!(!config.rich_input.enabled);
        assert!(config.rich_input.agent_panes_only);
        assert!(config.rich_input.show_send_preview);
        assert!(!config.rich_input.require_confirm_for_multiline);
        assert_eq!(config.rich_input.history_limit, 100);
        assert!(!config.rich_input.docked);
        assert_eq!(config.rich_input.dock_rows, 3);
    }

    #[test]
    fn agent_adapter_defaults_include_verified_control_actions() {
        let adapters = default_agent_adapters();
        let claude = adapters.get("claude").unwrap();
        assert_eq!(
            claude.resume_command.as_ref(),
            Some(&strings(&["claude", "--resume", "{session_id}"]))
        );
        assert_eq!(
            claude.resume_latest_command.as_ref(),
            Some(&strings(&["claude", "--resume"]))
        );
        assert_eq!(
            claude.detail_paths.as_ref(),
            Some(&strings(&["{home}/.claude/projects/{claude_project_path}"]))
        );

        let codex = adapters.get("codex").unwrap();
        assert_eq!(
            codex.resume_command.as_ref(),
            Some(&strings(&["codex", "resume", "{session_id}"]))
        );
        assert_eq!(
            codex.resume_latest_command.as_ref(),
            Some(&strings(&["codex", "resume", "--last"]))
        );
        assert_eq!(
            codex.detail_paths.as_ref(),
            Some(&strings(&["{home}/.codex/sessions", "{home}/.codex/log"]))
        );

        let copilot = adapters.get("copilot").unwrap();
        assert_eq!(
            copilot.resume_command.as_ref(),
            Some(&strings(&["copilot", "--resume={session_id}"]))
        );
        assert_eq!(
            copilot.resume_latest_command.as_ref(),
            Some(&strings(&["copilot", "--continue"]))
        );
        assert_eq!(
            copilot.detail_paths.as_ref(),
            Some(&strings(&[
                "{home}/.copilot/session-state/{session_id}",
                "{home}/.copilot/session-state",
            ]))
        );
        assert!(copilot
            .process_names
            .iter()
            .any(|name| name == "copilot-cli"));

        let antigravity = adapters.get("antigravity").unwrap();
        assert_eq!(
            antigravity.launch_command.as_ref(),
            Some(&strings(&["antigravity"]))
        );
        assert!(antigravity
            .process_names
            .iter()
            .any(|name| name == "antigravity-cli"));

        let opencode = adapters.get("opencode").unwrap();
        assert_eq!(
            opencode.resume_command.as_ref(),
            Some(&strings(&["opencode", "-s", "{session_id}"]))
        );
        assert_eq!(
            opencode.resume_latest_command.as_ref(),
            Some(&strings(&["opencode", "-c"]))
        );
        assert_eq!(
            opencode.attach_command.as_ref(),
            Some(&strings(&["opencode", "attach", "{attach_url}"]))
        );
        assert_eq!(
            opencode.detail_paths.as_ref(),
            Some(&strings(&[
                "{home}/.local/share/opencode/log",
                "{home}/.local/share/opencode/storage",
            ]))
        );
    }

    #[test]
    fn cursor_defaults_remain_detection_only() {
        let adapters = default_agent_adapters();
        let cursor = adapters.get("cursor").unwrap();

        assert!(cursor.enabled);
        assert!(cursor.process_names.iter().any(|name| name == "cursor"));
        assert!(cursor.resume_command.is_none());
        assert!(cursor.resume_latest_command.is_none());
        assert!(cursor.attach_command.is_none());
        assert!(cursor.detail_paths.is_none());
        // `launch_command` is deliberately exempt: it starts a fresh session
        // from a user click and never acts on a detected session, so it is not
        // one of the trust-gated control actions this test guards.
        assert!(cursor.launch_command.is_some());
    }
}

fn default_prefer_egl() -> bool {
    !cfg!(windows)
}

fn default_clean_exits() -> Vec<u32> {
    vec![]
}

fn default_inactive_pane_hsb() -> HsbTransform {
    HsbTransform {
        brightness: 0.8,
        saturation: 0.9,
        hue: 1.0,
    }
}

#[derive(FromDynamic, ToDynamic, Clone, Copy, Debug, Default)]
pub enum DefaultCursorStyle {
    BlinkingBlock,
    #[default]
    SteadyBlock,
    BlinkingUnderline,
    SteadyUnderline,
    BlinkingBar,
    SteadyBar,
}

impl DefaultCursorStyle {
    pub fn effective_shape(self, shape: CursorShape) -> CursorShape {
        match shape {
            CursorShape::Default => match self {
                Self::BlinkingBlock => CursorShape::BlinkingBlock,
                Self::SteadyBlock => CursorShape::SteadyBlock,
                Self::BlinkingUnderline => CursorShape::BlinkingUnderline,
                Self::SteadyUnderline => CursorShape::SteadyUnderline,
                Self::BlinkingBar => CursorShape::BlinkingBar,
                Self::SteadyBar => CursorShape::SteadyBar,
            },
            _ => shape,
        }
    }
}

const fn linear_ease() -> EasingFunction {
    EasingFunction::Linear
}

const fn default_one_cell() -> Dimension {
    Dimension::Cells(1.)
}

const fn default_half_cell() -> Dimension {
    Dimension::Cells(0.5)
}

const fn default_reverse_video_cursor_min_contrast() -> f32 {
    2.5
}

#[derive(FromDynamic, ToDynamic, Clone, Copy, Debug)]
pub struct WindowPadding {
    #[dynamic(try_from = "crate::units::PixelUnit", default = "default_one_cell")]
    pub left: Dimension,
    #[dynamic(try_from = "crate::units::PixelUnit", default = "default_half_cell")]
    pub top: Dimension,
    #[dynamic(try_from = "crate::units::PixelUnit", default = "default_one_cell")]
    pub right: Dimension,
    #[dynamic(try_from = "crate::units::PixelUnit", default = "default_half_cell")]
    pub bottom: Dimension,
}

impl Default for WindowPadding {
    fn default() -> Self {
        Self {
            left: default_one_cell(),
            right: default_one_cell(),
            top: default_half_cell(),
            bottom: default_half_cell(),
        }
    }
}

#[derive(FromDynamic, ToDynamic, Clone, Copy, Debug, Default)]
pub struct WindowContentAlignment {
    pub horizontal: HorizontalWindowContentAlignment,
    pub vertical: VerticalWindowContentAlignment,
}

#[derive(Debug, FromDynamic, ToDynamic, Clone, Copy, PartialEq, Eq, Default)]
pub enum HorizontalWindowContentAlignment {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Debug, FromDynamic, ToDynamic, Clone, Copy, PartialEq, Eq, Default)]
pub enum VerticalWindowContentAlignment {
    #[default]
    Top,
    Center,
    Bottom,
}

#[derive(FromDynamic, ToDynamic, Clone, Copy, Debug, PartialEq, Eq)]
#[dynamic(fallback = "bool")]
pub enum NewlineCanon {
    None,
    LineFeed,
    CarriageReturn,
    CarriageReturnAndLineFeed,
}

impl From<bool> for NewlineCanon {
    fn from(value: bool) -> Self {
        match value {
            true => NewlineCanon::CarriageReturnAndLineFeed,
            false => NewlineCanon::None,
        }
    }
}

#[derive(FromDynamic, ToDynamic, Clone, Copy, Debug, Default)]
pub enum WindowCloseConfirmation {
    #[default]
    AlwaysPrompt,
    NeverPrompt,
    // TODO: something smart where we see whether the
    // running programs are stateful
}

struct PathPossibility {
    path: PathBuf,
    is_required: bool,
}
impl PathPossibility {
    pub fn required(path: PathBuf) -> PathPossibility {
        PathPossibility {
            path,
            is_required: true,
        }
    }
    pub fn optional(path: PathBuf) -> PathPossibility {
        PathPossibility {
            path,
            is_required: false,
        }
    }
}

/// Behavior when the program spawned by wezterm terminates
#[derive(Debug, FromDynamic, ToDynamic, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExitBehavior {
    /// Close the associated pane
    #[default]
    Close,
    /// Close the associated pane if the process was successful
    CloseOnCleanExit,
    /// Hold the pane until it is explicitly closed
    Hold,
}

#[derive(Debug, FromDynamic, ToDynamic, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExitBehaviorMessaging {
    #[default]
    Verbose,
    Brief,
    Terse,
    None,
}

#[derive(Debug, FromDynamic, ToDynamic, Clone, Copy, PartialEq, Eq)]
pub enum DroppedFileQuoting {
    /// No quoting is performed, the file name is passed through as-is
    None,
    /// Backslash escape only spaces, leaving all other characters as-is
    SpacesOnly,
    /// Use POSIX style shell word escaping
    Posix,
    /// Use Windows style shell word escaping
    Windows,
    /// Always double quote the file name
    WindowsAlwaysQuoted,
}

impl Default for DroppedFileQuoting {
    fn default() -> Self {
        if cfg!(windows) {
            Self::Windows
        } else {
            Self::SpacesOnly
        }
    }
}

impl DroppedFileQuoting {
    pub fn escape(self, s: &str) -> String {
        match self {
            Self::None => s.to_string(),
            Self::SpacesOnly => s.replace(" ", "\\ "),
            // https://docs.rs/shlex/latest/shlex/fn.quote.html
            Self::Posix => shlex::try_quote(s)
                .unwrap_or_else(|_| "".into())
                .into_owned(),
            Self::Windows => {
                let chars_need_quoting = [' ', '\t', '\n', '\x0b', '\"'];
                if s.chars().any(|c| chars_need_quoting.contains(&c)) {
                    format!("\"{}\"", s)
                } else {
                    s.to_string()
                }
            }
            Self::WindowsAlwaysQuoted => format!("\"{}\"", s),
        }
    }
}

fn default_glyph_cache_image_cache_size() -> usize {
    256
}

fn default_shape_cache_size() -> usize {
    1024
}

fn default_line_state_cache_size() -> usize {
    1024
}

fn default_line_quad_cache_size() -> usize {
    1024
}

fn default_line_to_ele_shape_cache_size() -> usize {
    1024
}

#[derive(Debug, FromDynamic, ToDynamic, Clone, Copy, PartialEq, Eq, Default)]
#[dynamic(fallback = "bool")]
pub enum BoldBrightening {
    /// Bold doesn't influence palette selection
    No,
    /// Bold Shifts palette from 0-7 to 8-15 and preserves bold font
    #[default]
    BrightAndBold,
    /// Bold Shifts palette from 0-7 to 8-15 and removes bold intensity
    BrightOnly,
}

impl From<bool> for BoldBrightening {
    fn from(value: bool) -> Self {
        match value {
            true => Self::BrightAndBold,
            false => Self::No,
        }
    }
}

#[derive(Debug, FromDynamic, ToDynamic, Clone, Copy, PartialEq, Eq, Default)]
pub enum ImePreeditRendering {
    /// IME preedit is rendered by WezTerm itself
    #[default]
    Builtin,
    /// IME preedit is rendered by system
    System,
}

#[derive(Debug, FromDynamic, ToDynamic, Clone, Copy, PartialEq, Eq, Default)]
pub enum NotificationHandling {
    #[default]
    AlwaysShow,
    NeverShow,
    SuppressFromFocusedPane,
    SuppressFromFocusedTab,
    SuppressFromFocusedWindow,
}

fn validate_row_or_col(value: &u16) -> Result<(), String> {
    if *value < 1 {
        Err("initial_cols and initial_rows must be non-zero".to_string())
    } else {
        Ok(())
    }
}

fn validate_line_height(value: &f64) -> Result<(), String> {
    if *value <= 0.0 {
        Err(format!(
            "Illegal value {value}; it must be positive and greater than zero!"
        ))
    } else {
        Ok(())
    }
}

pub(crate) fn validate_domain_name(name: &str) -> Result<(), String> {
    if name == "local" {
        Err(format!(
            "\"{name}\" is a built-in domain and cannot be redefined"
        ))
    } else if name == "" {
        Err("the empty string is an invalid domain name".to_string())
    } else {
        Ok(())
    }
}

/// <https://github.com/wezterm/wezterm/pull/2435>
/// <https://github.com/wezterm/wezterm/issues/2771>
/// <https://github.com/wezterm/wezterm/issues/2630>
fn default_macos_forward_mods() -> Modifiers {
    Modifiers::SHIFT
}

fn default_colr_rasterizer() -> FontRasterizerSelection {
    FontRasterizerSelection::Harfbuzz
}
