# TGZ Terminal Configuration

These options are specific to the `tgzterminal` rebuild and preserve upstream
WezTerm compatibility unless noted.

## Settings tab

`CMD|,` (action `ShowSettings`, also in the command palette and in the menu
of a right click on the empty tab list) opens Settings as a tab. It covers the
fork's settings and a few basics (font, weight, size, line height, letter
spacing, ligatures, bold text, glyph hinting, built-in box drawing, colour
scheme, window opacity), grouped as Appearance, Colours, Sidebar, Agents,
Worktree, Changes, Input and Privacy; long sections are split by small headings
(Agents ends with **Animations**, one switch per `agent_ui.animations` key).
On/off settings are switches, filled with the accent only while on. Colours
holds one field per `sidebar_colors` key, plus the New Tab style. Opening a
colour field shows a grid of swatches (eight hues in five shades, and greys):
click one, or walk the grid with the arrows and press Enter. Any other colour
can still be typed, such as `#58a6ff`; a swatch shows it beside the field, and
clearing the field goes back to the theme's colour (an empty field reads
"Default").

**Layouts** lists your own `tgz_layouts` and edits them in a form: name,
arrangement (one of the six presets), where the panes start (the active
pane's folder or its project root), and one command line per pane (empty is
a shell; the first pane takes the main slot). Save writes the whole list as
`config.tgz_layouts = { … }` into the managed block; fields the form does not
show (a pane's `cwd`, `domain`, `label`, environment) are kept. Renaming or
deleting a layout moves or drops the key bound to it under Shortcuts. A file
that sets `tgz_layouts` itself keeps it: the section says on which line. A last section, Shortcuts, lists the fork's actions, every pane
layout preset and each `tgz_layouts` entry with the keys bound to them right
now. Click a row (or `Enter` on it) and press the new keys: they are bound at
once, unless they already do something else, in which case the row names
that and `Enter` confirms. `Backspace` while it waits leaves the action
without keys; `Backspace` on a changed row (marked `•`) restores the
default. The new keys replace the action's default ones (written as
`DisableDefaultAssignment` entries). A row your config already binds in its
own `config.keys` shows a lock and is changed there instead.

The bindings go into the managed block, one line per binding, tagged with the
action so the next change replaces exactly those lines:

```lua
config.keys = config.keys or {}
table.insert(config.keys, { key = 'g', mods = 'ALT|SUPER', action = require('wezterm').action.ApplyPaneLayout 'Grid' }) -- tgz-key: ApplyPaneLayout(Grid)
```

Font and colour scheme open a list: every installed font family (gathered in
the background the first time), or every colour scheme, yours and the
built-in ones, with "None" on top. Type to filter, names that start with what
you typed come first. A font the system does not list can still be entered by
name.

A search field at the top (or just start typing letters) finds settings in
every section by label, help text or Lua key, grouped by section; `Down` or
`Enter` moves into the results, `Esc` steps back and then clears it.

Agents → Ring colours shows each preset with its pair of colours (warm, cool);
under it, five colour fields give one animation a colour of its own
(`agent_ui.animations.colors`: working ring arcs `ring_a`/`ring_b`, finished
ring `resolve`, `waiting_glow`, `dot_pulse`). An empty field follows the
preset. Like every Animations setting, writing one creates the
`agent_ui.animations` table, which retires the old `pulse_working_dot = false`
master switch.

Font weight is written as part of `font` (`wezterm.font(name, { weight = … })`),
and changing the family keeps a weight already set. Ligatures write
`harfbuzz_features` (`calt=0`, `clig=0`, `liga=0` when off). Letter spacing is
upstream's `cell_width`. Everything else WezTerm offers for fonts
(`font_rules`, `underline_thickness`, `freetype_render_target`, …) still works
in Lua.

From the keyboard:

| Key | Does |
|-----|------|
| `Up` / `Down`, `PageUp` / `PageDown` | Move between rows. |
| `Left` / `Right` | Off / On, previous / next choice, less / more. |
| `Enter` or `Space` | Flip a switch; open a text field or a list. |
| `Tab` / `Shift+Tab` | Next / previous section. |
| `Esc` | Leave the row, or cancel what is being typed. |
| in a list: `Up` / `Down`, `PageUp` / `PageDown`, `Enter` | Move the highlight; take it. |

Your `wezterm.lua` stays the one place a setting lives. A change is written
to it right away:

- A setting the file already sets as a plain value is rewritten where it
  stands, whether that is `config.font_size = 16` or a field of the returned
  table (`font_size = 16.0,`, also nested, e.g. `rich_input = { dock_rows = 3 }`).
  Comments and layout are kept. A font keeps its options: only the family
  name inside `wezterm.font("...", { ... })` changes.
- A setting the file does not mention is recorded in a marked block just
  before the final `return`:

  ```lua
  -- >>> TGZTerminal settings (managed by the Settings tab, edit freely)
  config.diff_panel = config.diff_panel or {}
  config.diff_panel.long_lines = 'Scroll'
  config.sidebar_footer_max_per_row = 4
  -- <<< TGZTerminal settings

  return config
  ```

  A file that ends in `return { ... }` is changed once to
  `local config = { ... }`, the block, and `return config`. Lines you add to
  the block yourself are kept.
- A setting the file computes (a function call, a condition, a value assigned
  twice, an assignment inside an `if`) is shown with the line it is on and
  cannot be changed from the tab; the button opens the file.

Nothing is written unless the edited file still loads: it is evaluated first,
and a failure is shown in the tab instead. The first change of a run keeps the
file as it was in `<name>.tgz-bak` beside it. A linked dotfile is written
through the link. With no config file at all, the first change creates
`wezterm.lua` in the config directory. A file that ends in neither
`return <name>` nor `return { ... }` (for example `return require 'mine'`) is
shown read-only.

Not in the tab on purpose: `agent_ui.enable_control_actions`, and settings the
sidebar switches at runtime (`sidebar_auto_hide`), whose per-window state would
hide what the file says.

## Sidebar

```lua
config.sidebar_enabled = true
config.sidebar_width_px = 400
config.sidebar_collapsed_width_px = 48
config.sidebar_auto_hide = true
config.sidebar_position = "Left"
config.sidebar_tab_density = "Comfortable"
config.sidebar_tab_title_source = "Title"
config.sidebar_tab_metadata = { "GitBranch", "WorkingDirectory" }
config.sidebar_tab_hover_details = false
config.sidebar_scroll_bar = true
config.sidebar_show_ports = true
config.sidebar_show_pr_status = true
```

| Key | Type | Default | Accepted values / notes |
|---|---|---|---|
| `sidebar_enabled` | bool | `true` | Replaces the top tab strip with a vertical sidebar, which reserves horizontal space for the terminal grid. |
| `sidebar_width_px` | int px | `400` | Calibrated for 2x; scaled by display density (see below). Floored at `sidebar_collapsed_width_px`. |
| `sidebar_collapsed_width_px` | int px | `48` | Also the reserved width under `sidebar_auto_hide`, where it is forced to at least 48. |
| `sidebar_auto_hide` | bool | `true` | Reserves only the collapsed width and expands the sidebar as an overlay on hover. The in-app toggle persists to `tgz-ui-state.json` and then takes precedence over this key. |
| `sidebar_position` | enum | `"Left"` | `"Left"`, `"Right"`. With `"Right"` the terminal scroll bar moves to the left of the panes, so it is never drawn over the sidebar. |
| `sidebar_theme` | enum | `"Auto"` (`"Brand"` in a build with a brand palette) | `"Auto"`, `"Modern"`, `"FollowColorScheme"`, `"Brand"`. `Auto` derives the sidebar from `colors.tab_bar` when the scheme defines it, else from `colors.background` + `colors.foreground`, else uses the fork's near-black palette. `Modern` pins that near-black palette regardless of the scheme. `Brand` pins the chrome of the brand this binary was compiled with: dark base tinted with `BRAND_NEUTRAL`, `BRAND_ACCENT` for active/focus, `BRAND_ATTENTION` for attention. Every variant is chrome only — terminal colours are never touched. See [Build flavours](#build-flavours). |
| `sidebar_tab_density` | enum | `"Comfortable"` | `"Comfortable"`, `"Compact"`. `Compact` also suppresses the metadata sub-line entirely. |
| `sidebar_new_tab_style` | enum | `"Filled"` | `"Filled"`: `+ New Tab` is the one filled button of the sidebar, in `sidebar_colors.new_tab` (default: the accent). `"Plain"`: drawn like the footer's other buttons. Either way the bound shortcut (`⌘T`) shows at its right when there is room. Also in Settings → Colours. |
| `sidebar_tab_grouping` | enum | `"Auto"` | `"Auto"`: a new tab joins the group of the project folder (nearest `.git`) it starts in and stays there when it changes folder; tabs with no project sit under "Other". `"Manual"`: tabs are grouped only by hand. `"Off"`: one flat list, no headers. Drag a tab onto a tab or the header of another group to move it there, or use "Move to group" in the tab's right-click menu; click a header to fold the group. "New group…" (tab menu, header menu, or the empty part of the list) names a group of your own in the search field: Enter keeps it, Esc cancels. A header's right-click menu renames or deletes your own groups, re-sorts tabs by folder, and closes the group's tabs. Your groups' names are remembered across restarts; which tab was in which group is not. Groups are contiguous in the tab order, so `ActivateTab` numbers match the rows shown. |
| `sidebar_font` | font | unset | Font of the sidebar's own text, e.g. `wezterm.font 'Inter'`. Unset: `window_frame.font`, which defaults to the bundled Roboto. The terminal font stays the fallback, so icon glyphs keep resolving. |
| `sidebar_font_size` | number | `13` on macOS, `10` elsewhere | Size of `sidebar_font` in points. Follows the display's DPI, not the terminal font size. |
| `sidebar_tab_font_size` | number | *(unset)* | Text size of the tab list (tab rows, group headers, pane and subagent rows), in points. Unset follows `sidebar_font_size`. Row heights grow with it. |
| `sidebar_agents_font_size` | number | *(unset)* | Text size of the Agents section, in points. Unset follows `sidebar_font_size`. |
| `sidebar_button_font_size` | number | *(unset)* | Text size of the footer buttons and the search field, in points. Unset follows `sidebar_font_size`. Menus, dialogs and panels keep `sidebar_font_size`. |
| `sidebar_colors` | table | `{}` | Colour of each part of the fork's chrome: the sidebar, menus, the tab palette and dialogs, the Worktree and Changes panels and the Settings tab. Every key is optional; an unset one keeps what `sidebar_theme` derives. Keys: `background`, `row`, `row_active`, `row_hover`, `row_pressed`, `row_working`, `field`, `field_focused`, `divider`, `menu_border`, `text`, `text_idle`, `text_meta`, `accent` (focus, selections, the active rail; default for `new_tab` and `ring_running`, and takes precedence over `agent_ui.animations.colors.ring_b`), `attention` (an agent waiting for you; default for `ring_waiting`), `focus_ring` (the ring around whatever has keyboard focus; default a soft lavender, `#a99bd6`, never white), `new_tab`, `new_tab_text` (default: black or white, whichever reads), `ring_track`, `ring_running`, `ring_waiting`. (`quota` is still accepted but no longer drawn: the `Σ` button's meter takes the quota bars' colours.) Values are anything `colors` accepts, e.g. `config.sidebar_colors = { accent = '#58a6ff', new_tab = '#3fb950' }`. Also in Settings → Colours. The diff colours of the Changes panel come from the terminal palette (`colors.ansi`). |
| `window_title_app_name` | bool | `true` | Title bar text when no `format-window-title` handler sets one: the app's name (`TGZTerminal`, or the brand name a build is compiled with). `false` gives upstream's title, the active pane's with `[n/m]` when there are several tabs. A `format-window-title` handler always wins. |
| `sidebar_tab_title_source` | enum | `"Title"` | `"Title"`, `"Command"`, `"WorkingDirectory"`, `"GitBranch"` |
| `sidebar_tab_metadata` | list of enum | `{ "GitBranch", "WorkingDirectory" }` | Elements: `"GitBranch"`, `"WorkingDirectory"`. `"GitBranch"` is the nearest checkout's branch, **git or Subversion**: for an SVN working copy it is read from `.svn/wc.db` (no `svn` process) and named by the repository layout (`trunk`, the name after `branches/` or `tags/`, else the last path segment). `"WorkingDirectory"` is the folder's name, or `~` for a home folder. In a WSL pane without OSC 7 both follow the bound agent session's directory rather than the `wsl.exe` host's Windows home. |
| `sidebar_tab_hover_details` | bool | `false` | Shows the metadata sub-line on the active/hovered row — **and makes every row two text lines tall** whether or not you hover, so fewer tabs fit on screen. |
| `sidebar_scroll_bar` | bool | `true` | Slim tab-list scrollbar when the list overflows. Reserves a 30px gutter, which narrows every row's text budget. |
| `sidebar_show_ports` | bool | `true` | Adds the TCP ports the tab's programs listen on to its metadata line (`:3000 :5173`, at most three, then `+N`). The tab's right-click menu gets an *Open localhost:&lt;port&gt;* row for each. Read every 5 seconds on a worker thread: `lsof` on macOS, `/proc` on Linux (`lsof` as a fallback), `netstat -ano` on Windows. A port is shown when a process in the tab's process tree owns it. A server inside WSL belongs to the distro, not to the pane's Windows process, so it is not shown. Also in Settings → Sidebar. |
| `sidebar_show_pr_status` | bool | `true` | Adds the pull request of the tab's branch to its metadata line: `PR #12 open`, `draft`, `checks running`, `checks failing`, `merged` or `closed`. The tab's right-click menu gets *Open pull request #12*. Needs the GitHub CLI (`gh`) on PATH and logged in; without it nothing is shown and nothing runs. `gh pr view <branch>` runs on a worker thread, once a minute per repository and branch. Also in Settings → Sidebar. |

### Tab and group colours, group names

These are set in the app and kept in `tgz-ui-state.json`. Tab colours can
also be set from key bindings (see *From the keyboard* below).

- **Rename any group**: right click a group header → *Rename group…*. A
  project group or "Other" keeps its folder as its identity and just shows
  your name; an empty name brings the folder name back. A group you made is
  renamed outright.
- **Delete a group**: the × on a hovered group header, or right click →
  *Delete group*, removes the group (with its name and colour) and keeps its
  tabs: they move to the group above (the group below when it was the first,
  "Other" when it was the only one) and stay there. Right click → *Delete
  group and its tabs* closes the tabs too, asking first when one is still
  running something; cancelling keeps the group. A project group you deleted
  comes back only when a new tab opens in that folder. "Other" cannot be
  deleted while it is the only group.
- **Group colour**: right click a group header → *Group colour…*. Every tab in
  the group is tinted with it, and a dot before the header's name shows it.
- **Tab colour / text colour**: right click a tab (row or rail tile) → *Tab
  colour…* / *Text colour…*. A tab's own colour wins over its group's. Text
  left on *Auto (readable)* picks light or dark against the row; pick one
  yourself when Auto is not what you want.
- **From the keyboard**: `CMD|SHIFT|k` (`ShowTabColorPicker`) opens the
  picker for the active tab. `SetTabColor` colours it straight away, so you
  can bind one key per colour:

  ```lua
  local act = wezterm.action
  config.keys = {
    { key = 'r', mods = 'CMD|ALT', action = act.SetTabColor { color = '#c0504d' } },
    { key = 'b', mods = 'CMD|ALT', action = act.SetTabColor { color = '#4f81bd' } },
    { key = '0', mods = 'CMD|ALT', action = act.SetTabColor {} }, -- clear
  }
  ```
- The picker is the same 48-swatch grid as the Settings tab's colour fields.
  Hovering a swatch (or moving to it with the arrow keys) previews it on the
  row; `Enter` picks, `Esc` leaves everything as it was. *Default* removes the
  colour.
- On a coloured row the agent ring, its running and waiting colours and the
  amber "waiting" text are pushed lighter or darker until they keep at least
  3:1 contrast against the row, so status stays readable on any tint. Rows
  without a colour look exactly as before.
- A tab's colour is remembered by the folder (project root) the tab was in
  when you coloured it: after a restart, a tab that opens there gets it back,
  which includes agent sessions reopened by the restore. Group names and
  colours persist by group (folder path for project groups).

### Sidebar search

The search field at the top of the sidebar filters the tab list as you type,
and opens a list of everything else the query finds, in sections:
**Commands** (the command palette's), **Layouts** (presets and your
`tgz_layouts`), **SSH hosts**, **Sessions** (past agent sessions, matched on
their title, **first prompt**, folder and branch), **Files** (of the active
pane's project) and **In scrollback**. `Up`/`Down` walk the list, `Enter`
acts: runs the command, applies or opens the layout, connects, resumes the
session, opens the file in the Worktree's editor (`file-tree-open-file` sees it
first), or shows the line in its pane.

A prefix narrows the search to one kind and shows more of it: `>` commands,
layouts and ssh hosts, `@` sessions, `/` files, `#` scrollback.

- **Files** are listed on a worker, from `git ls-files` (or a walk of the
  folder), kept 30 s per project. A pane on another machine has none. In a
  WSL pane the files come from that distro through `\\wsl.localhost\`; a
  distro without a live pane is never touched, so a stopped one stays stopped.
- **Scrollback** is searched only for three characters or more, in the
  memory of this window's local panes, at most 30 lines. Nothing is indexed,
  written or logged (only counts), and each line shown passes through
  `secret_masking` first.

```lua
config.sidebar_search = {
  commands = true,    -- commands, layouts, ssh hosts
  files = true,
  sessions = true,
  scrollback = true,
}
```

The same switches are in Settings → Sidebar. The sessions menu matches on a
session's first prompt and folder too.

### Tab rows, tab palette and the close dialog

Each tab row has two lines: what the tab is doing (an agent's session title, else the tab title), then who
and in what state (`Claude · running · main`, or branch and folder for a plain tab). The ring on the left
shows how full the agent's context window is, in percent; it turns while the agent runs, turns to the
attention colour and pulses while it waits for you, and is grey when idle. The number needs a transcript
that records usage (Claude, Codex); other agents show the ring without one. Subagents at work are listed
under their tab.

`ShowTabNavigator` opens a floating palette instead of the full-screen list: type to filter, Up/Down or Tab
to move, Enter to switch, Esc or a click beside it to close.

Closing a tab or pane that is still running something asks in a dialog that names what would be stopped.
Enter and Esc keep it open; `y` or the named button closes. Closing the window asks in the same dialog.

The tab list scrolls with the mouse wheel when there are more tabs than visible
rows.

### Width, density and the resize grip

The two width keys are calibrated for a 2x (Retina) display and scaled by
display density, so the sidebar keeps a consistent physical size across
monitors. macOS reports DPI on a 72 base (2x ≈ 144, 1x ≈ 72); other platforms
use 96 (2x ≈ 192). The factor is `(dpi / base) / 2` clamped to `0.5..=1.25`, so a
2x display uses the configured values verbatim and a 1x display halves them.

Dragging the sidebar's inner edge resizes it between `max(collapsed_width, 140)`
and half the window width. A dragged width is kept verbatim (it is an explicit
physical-pixel choice) and is **not** persisted — restart returns to
`sidebar_width_px`.

Two thresholds change the *layout* rather than just the text:

- at 96px and below the search row and the auto-hide toggle are dropped.

The footer is three rows by default. **New Tab** takes the whole bottom
row: it is the most used button, so it gets the largest target. Above it sits
the **launch row** of the things that open panes, in thirds — the agent
launcher, SSH (which offers "New SSH connection" until there is a host), and
**Layouts** (see [Pane Layouts](#pane-layouts)). On top sits the **view strip**: toggles for what is on
show — Worktree (folder), Changes (a diff icon), the agent toolbelt (wrench) and
Secure Keyboard Entry (lock) — lit while their panel or mode is on. The
toggles share the row equally, and a sidebar wide enough for all of them adds
a word beside each icon (`Files`, `Diff`, `Tools`, `Lock`). When the strip is
too narrow for all of them the lock goes first, then the wrench.

Resting the pointer on an icon for half a second names it, says what a
right-click opens, and shows its shortcut when one is bound.

#### Arranging the footer

That layout is the default, not a fixed one. The footer is a list of rows, and
the buttons of a row share it equally.

**By dragging.** Right-click the empty part of the tab list and pick
**Customize buttons…** (or run "Customize sidebar buttons" from the command
palette, `CustomizeSidebarButtons`). A bar appears above the footer; while it
is there the buttons drag instead of acting:

- drag a button onto another to put it beside that one, in the same row or a
  different one (a row holds five buttons, see `sidebar_footer_max_per_row`);
- drag it above the footer to give it a row of its own (up to five rows);
- drag the grip between two buttons to make the left one wider or narrower:
  the buttons after it shrink to make room, down to a square, and when they
  cannot shrink any more the row's last button moves to the row above;
- a row that loses its last button disappears;
- **+** lists the buttons that are not in the footer; pick one to add it;
- right-click a button and pick **Remove button** to take it out (the last
  one stays);
- **Reset** restores the default, **Done** or `Esc` keeps the arrangement.

The arrangement is remembered across restarts.

**More buttons.** Besides the eight of the default footer, **+** offers:

| Button | Lua name | Does |
|--------|----------|------|
| Recent sessions | `Sessions` | Opens the sessions menu at the button. |
| Usage and limits | `Usage` | Opens the usage popup at the button. |
| Settings | `Settings` | Opens the Settings tab. |
| Command palette | `CommandPalette` | Opens the command palette. |
| Split right / down | `SplitRight`, `SplitDown` | Splits the active pane. |
| Mosh hosts, ET hosts | `Mosh`, `Et` | The host menu, filtered to that transport (`:mosh`, `:et` in its search field). Offered when such a host exists. |
| Tower | `Tower` | Opens Tower, in builds that have it and with `tower.enabled`. |
| *agent* | `agent:<adapter>` | Starts that agent where the launcher would. One per installed agent. |
| *agent* in a new tab | `agent-tab:<adapter>` | Starts that agent in a tab of its own, whatever `open_in` says. |
| your own | `custom:<id>` | A button from `sidebar_buttons`, below. |

**Your own buttons.** `sidebar_buttons` defines buttons by id:

```lua
config.sidebar_buttons = {
  deploy = { label = 'Deploy', icon = '\u{f135}', command = 'make deploy' },
  launcher = { label = 'Launcher', action = wezterm.action.ShowLauncher },
}
```

| Field | Meaning |
|-------|---------|
| `label` | Text on the button; the id when unset. |
| `icon` | One glyph before the label, shown alone when the button is narrow. Glyphs of the bundled Symbols Nerd Font show on every platform. |
| `command` | A command line run in a new tab. It is split into words the way a shell would, but no shell runs it: write `sh -c '...'` for pipes or variables. |
| `action` | Any key assignment; used when there is no `command`. |

A button needs a `command` or an `action` to be offered. Defining it does not
place it: add it with **+**, or name it `'custom:deploy'` in `sidebar_footer`.
The Settings tab's **Buttons** section edits four of them (`custom1` to
`custom4`: label, command, icon); **+ → Custom button…** goes there.

**From Lua.** `sidebar_footer` fixes the layout in config, rows top to bottom:

```lua
config.sidebar_footer = {
  { 'Agent', 'Ssh' },
  { 'Worktree', 'Changes', 'NewTab' },
}
```

Names: `Worktree`, `Changes`, `Toolbelt`, `SecureInput`, `Agent`, `Ssh`,
`Layouts`, `NewTab`, and the ones in the table above. A button left out is not shown (its action stays in the command
palette). A button with nothing to offer — `Ssh` with no host, `Changes` with
the panel disabled — is skipped either way. While `sidebar_footer` is set it
wins over a dragged arrangement, and Customize says so instead of starting.

Widths are relative weights within a row; a button that is not named weighs 1:

```lua
-- New Tab twice as wide as each button it shares a row with.
config.sidebar_footer_weights = { NewTab = 2 }
-- At most three buttons to a row (default 5, 1 to 7).
config.sidebar_footer_max_per_row = 3
```

Setting `sidebar_footer_weights` fixes the layout from Lua just as
`sidebar_footer` does. `sidebar_footer_max_per_row` only sets the limit and
leaves dragging on.

| Key | Default | Meaning |
|-----|---------|---------|
| `sidebar_footer` | unset | Footer rows, top to bottom; see above. |
| `sidebar_footer_weights` | `{}` | Relative button widths within a row, by button name. |
| `sidebar_footer_max_per_row` | `5` | Most buttons a footer row holds (1 to 7). |
| `sidebar_buttons` | `{}` | Buttons of your own, by id; see above. |

Every footer button follows the same rule: a left-click does the button's one
action, a right-click (Ctrl+click on macOS) opens its menu of alternatives.

On a tab row, Copy and `×` are drawn on the active row and on the row under
the pointer; their click areas are there on every row.

Everything else adapts by measuring: each label picks the widest variant that
fits its box — an adapter's `label → short_label`, `+ New Tab → + Tab → +`,
`SSH · host → host → >_` — and falls back to its icon or dot alone rather than
rendering a clipped word. The default of 400 is the width at which a full
adapter label fits its half of the launch row at a typical 14px
cell, with headroom for wider monospace faces.

### Pane rows

A tab with more than one pane gets a chevron on its row. Clicking the chevron
shows the tab's panes as indented child rows; clicking it again hides them.
Tabs with a single pane have no chevron and are unchanged — their one pane is
what the tab row already describes.

- Clicking a pane row focuses that pane, switching tabs if needed.
- Hovering a pane row reveals a `×` that closes just that pane. A pane whose
  foreground process would normally prompt on close still gets the standard
  confirmation overlay, so an agent mid-task is never killed by a stray click.
  Closing a tab's last pane goes through the tab-close path instead of leaving
  an empty tab behind.
- A pane on another host is labelled `(remote)`, so a local agent split off an
  SSH shell is visibly distinct from the shell beside it.

The Worktree browser gets a pane row too, so it can be closed by hand if it
ever outlives its picker process.

Which tabs are expanded is remembered across restarts in `tgz-ui-state.json`.
Tab index is the only identity the row list has, so reordering or closing tabs
between sessions can shift which tab comes back expanded.

## Tab close context menu

```lua
config.tab_close_context_menu = true
```

Right-clicking the × (close button) of a tab opens a submenu offering to close
the surrounding tabs without touching the one you clicked. The menu appears on
both surfaces — the top tab bar and the sidebar — and labels itself accordingly:

| Entry (sidebar) | Entry (tab bar) | Effect |
|---|---|---|
| Close Tabs Above | Close Tabs to the Left | Close every tab with a lower index than the clicked one |
| Close Tabs Below | Close Tabs to the Right | Close every tab with a higher index than the clicked one |
| Close All Other Tabs | Close All Other Tabs | Close every tab except the clicked one |

The clicked tab is always preserved, so the window never empties. Batch closes
are silent — they bypass the per-tab confirmation overlay that a normal
left-click × would still show when a tab's foreground process needs prompting.
Setting `tab_close_context_menu = false` disables the submenu entirely and
restores right-click to its upstream behaviour (opening the tab navigator).

## Scrollbar

```lua
config.enable_scroll_bar = true
config.scroll_bar_auto_hide = false
```

`scroll_bar_auto_hide` hides the terminal scrollbar thumb until it is hovered,
dragged, or the pane is scrolled back.

### Wheel scrolls shell history, scrollbar gone

That pane is on the **alternate screen**: a full-screen program (vim, less,
tmux, an upgrade dialog, Claude Code) switched to it and died before switching
back. The alternate screen has no scrollback, so there is no scrollbar, and the
wheel is sent as arrow keys — which the shell reads as history. A new tab is
unaffected because it starts with a fresh terminal state.

```lua
config.heal_stranded_alt_screen = true -- default
```

With it on, a wheel event over a stranded pane first returns it to the primary
screen, so the wheel scrolls output again and the scrollbar comes back. A pane
counts as stranded when it is on the alternate screen and either

- its **own shell** is back in front (local panes), or
- a shell has **marked its prompt** there with OSC 133 since the switch. This is
  the case that also works behind `ssh` and `et`, such as tmux on a server that
  died in an upgrade. Full-screen programs never send the mark, and tmux and
  screen keep their inner shells' marks to themselves, so a live tmux or a
  remote vim is never touched.

The remote shell has to send the mark. fish 4.0 and newer do it by default.
For bash or zsh, source WezTerm's shell integration (`wezterm.sh`) on the server.
For older fish, add to `~/.config/fish/config.fish`:

```fish
function __osc133_prompt --on-event fish_prompt
    printf '\e]133;A\a'
end
```

Without a mark the terminal cannot tell a stranded remote prompt from remote vim,
so the pane is left alone. Fix it with the command palette entry **Leave
alternate screen** (`LeaveAlternateScreen`), which keeps the screen and
scrollback, unlike **Reset terminal** (`ResetTerminal`). It has no default key;
bind one if you hit this often:

```lua
config.keys = {
  { key = 'L', mods = 'CMD|SHIFT', action = wezterm.action.LeaveAlternateScreen },
}
```

`mosh` always runs on the alternate screen (mosh-client draws the whole screen
itself), so in a mosh tab the wheel stepping through history and the missing
scrollbar are normal in every terminal; leaving the alternate screen there would
only scramble mosh's output.

Every switch onto or off the alternate screen is logged at `info` with the pane
id and its foreground process (`pane 7: alt screen entered; foreground
Some("/usr/bin/ssh")`), so the log says which pane was switched and by what.

## File Browser

The Worktree button (and `wezterm.action.OpenFileBrowser`) opens the
**Worktree panel**: a folder tree the terminal draws itself, docked on the left
beside the sidebar. It follows the directory of the tab's shell pane — the
repository root when that directory is inside a git or svn working copy — and is
read again every couple of seconds while it is open.

- Click a folder to open or close it. Open folders are remembered per root
  across restarts.
- Click a file to select it, and click it again to open it in the editor.
  The editor runs in a new split to the right of the shell pane, in the same
  domain, so a WSL tab gets the distro's own `vim`.
- The header buttons close the panel, read it again now, close every
  folder, open the filter, and open the quick preview. Drag the panel's right edge to resize it.
- Files git reports carry a letter on the right — `M` modified, `A` added,
  `U` untracked, `R` renamed, `D` deleted, `!` conflicted — in the terminal's
  ANSI yellow, green or red, and a folder carries a dot in the colour of the
  strongest change inside it. A dot in the accent colour marks files an agent
  in the tab edited (fainter: only mentioned in a shell command), and the
  folders holding them.
- The panel watches its root, so a written file shows up at once; across the
  WSL filesystem bridge, where change notifications are unreliable, it relies
  on the two-second re-read.

### Quick preview

The eye button (or <kbd>Space</kbd> on a file, or <kbd>p</kbd>) opens a
read-only preview under the rows: the first 2,000 lines (128 KB) of the
selected file, with line numbers, following the selection while it is open.
Binary files show their size instead. The wheel scrolls it, and the line
between the rows and the preview drags to share the height. When git reports
the file as changed, a **Changes** button opens the Changes panel scrolled to
its diff.

### Opening files

Files open in `editor_command` (`vim` unless set), by default in a split to
the right of the shell pane; `editor_placement = "Tab"` opens them in a new
tab instead (middle click always does).

With `reuse_editor_pane = true` (the default) and a vim-family editor (`vim`,
`nvim`, `vi`), the next file goes to the vim the panel opened earlier in the
same tab, while it is still running there: the panel sends it
<kbd>Ctrl-\</kbd><kbd>Ctrl-N</kbd> `:drop <file>`, which switches to the
file's window if it is open and edits it otherwise. Other editors, a vim that
has quit, and WSL panes (whose running program cannot be seen from Windows)
get a new split each time. So does a file whose path holds a control
character (a newline, an Escape, …): typed into vim, it would end the `:drop`
and run the rest of the name as vim commands, so the path goes to a new
editor as an argument instead.

To decide yourself what happens, handle `file-tree-open-file`. It receives
the window, the pane the tree follows and the file's path; return `false` to
skip the default:

```lua
wezterm.on('file-tree-open-file', function(window, pane, path)
  if path:match('%.md$') then
    window:perform_action(
      wezterm.action.SpawnCommandInNewTab { args = { 'glow', '-p', path } },
      pane
    )
    return false
  end
  -- anything else: the default editor
end)
```

### Mouse

| Gesture | Action |
|---|---|
| Click | Select a file; open or close a folder |
| Click a selected file again (double click) | Open it in the editor |
| <kbd>Cmd</kbd>-click (<kbd>Ctrl</kbd>-click off macOS) | Add the row to the selection, or take it out |
| <kbd>Shift</kbd>-click | Select every row from the last one clicked |
| Middle click on a file | Open it in the editor in a new tab |
| Right click | The menu below, for the row (or every selected row) |
| Drag onto a folder | Move the dragged rows there. Rest on a closed folder to open it; drop below the last row for the top folder. Moving more than one item asks first, and nothing is ever overwritten: when a name is taken, nothing moves. |
| Drag onto a terminal pane | Paste the dragged paths into it, quoted for its shell (Linux paths for a WSL pane), and move the keyboard there. A control character in a name is spelled as `\xHH` (bash and zsh `$'…'`, fish escapes), never pasted as itself |
| Drag near the top or bottom edge | Scroll while dragging |
| Scroll bar | Drag the thumb; click the track to page |

Dragging a selected row takes the whole selection along. The pointer turns
into a "no drop" sign over places a drop would do nothing, such as the folder
the rows are already in.

### Right-click menu

On a file: **Open**, **Open in New Tab**, **Open with Default App**,
**Reveal in Finder** (Explorer, file manager), **Copy Path**, **Copy Relative
Path**, **Paste Path into Shell** (into the pane the tree follows), **cd
Here**, **New File…**, **New Folder…**, **Rename…** and **Move to Trash**.
A folder has the same without the two Opens. With several rows selected the
menu offers what applies to all of them: reveal, the copies, paste and trash.
Below the last row it offers New File/Folder, cd Here, Reveal and Copy Path
for the top folder.

- **Add Path to Input** appears when the pane the tree follows is an agent
  and `rich_input.docked` is on. It opens that pane's docked input strip if
  needed, adds the selected paths (Linux paths for a WSL pane; a path with
  spaces in double quotes) and focuses the strip. Nothing is sent until you
  press `Ctrl+Enter`.
- **cd Here** types `cd -- <folder>` into the shell, quoted for it (also
  PowerShell and cmd). When the pane runs an agent instead, a new shell opens
  in that folder beside it rather than typing into the agent's prompt. A
  folder name with a control character in it is typed as `$'…'` for bash,
  zsh and ksh and with `\xHH` escapes for fish; for any other shell such a
  folder also gets a new shell beside the pane, since typing it would press
  those keys.
- **New File… / New Folder… / Rename…** name the row in place: a field opens
  in the tree, <kbd>Enter</kbd> saves, <kbd>Esc</kbd> or a click elsewhere
  cancels. A name that is taken is refused; nothing is overwritten.
- **Move to Trash** uses the system trash (Finder's on macOS, the Recycle Bin
  on Windows through the PowerShell that ships with it, and on Linux `gio
  trash` or trash-cli, else the home trash `~/.local/share/Trash` directly,
  laid out as file managers expect), so it can be undone from there; nothing
  is deleted outright. Without `gio`, items on another disk than your home
  cannot be trashed and say so. Several items ask first. Network and WSL
  paths have no Recycle Bin on Windows, so trashing there fails and says so.

### Keyboard

Click the panel, or use `wezterm.action.FocusFileTree`, to give it the
keyboard; its edge takes on the accent colour. A click anywhere else, or
<kbd>Esc</kbd>, gives the keyboard back to the terminal. Keys held with
<kbd>Ctrl</kbd>, <kbd>Alt</kbd> or <kbd>Super</kbd> always go on to your key
bindings.

| Key | Action |
|---|---|
| <kbd>↑</kbd> <kbd>↓</kbd> / <kbd>k</kbd> <kbd>j</kbd> | Move the selection |
| <kbd>←</kbd> / <kbd>h</kbd> | Close the folder, or go to the folder holding the row |
| <kbd>→</kbd> / <kbd>l</kbd> | Open the folder, or step into it |
| <kbd>Enter</kbd> / <kbd>o</kbd> | Open the file in the editor, or open/close the folder |
| <kbd>Space</kbd> on a folder | Open/close it |
| <kbd>PgUp</kbd> <kbd>PgDn</kbd>, <kbd>Home</kbd>/<kbd>g</kbd>, <kbd>End</kbd>/<kbd>G</kbd> | Page, first, last |
| <kbd>/</kbd> | Filter |
| <kbd>-</kbd> | Close every folder |
| <kbd>R</kbd> | Read the tree again now |
| <kbd>.</kbd> | Show or hide dotfiles until restart |
| <kbd>Space</kbd> on a file, <kbd>p</kbd> | Open or close the quick preview |
| <kbd>F2</kbd> | Rename |
| <kbd>a</kbd> / <kbd>A</kbd> | New file / new folder beside the selection (inside a selected folder) |
| <kbd>Delete</kbd> | Move the selection to the Trash |
| <kbd>y</kbd> / <kbd>Y</kbd> | Copy the absolute / relative paths of the selection |

The filter fuzzy-matches every file under the root (from `git ls-files` in a
repository, else a walk honouring the same ignore rules, up to 200,000 files)
and shows the best 500 matches as a tree of their own with the matched
characters highlighted. Typing edits the query, the arrows and <kbd>Enter</kbd>
still move through and open the matches, and <kbd>Esc</kbd> (or
<kbd>Backspace</kbd> on an empty query) closes the filter and lands on the
selected file in the full tree.

Panes on another machine (an `ssh` session, an SSH domain) still open the
fzf **picker** in a split pane, as do all panes with `ui = "Picker"`.

```lua
config.file_browser = {
  editor_command = { "nvim" }, -- default: vim
  ui = "Panel",               -- or "Picker"
  width_px = 560,
  show_hidden = true,
  respect_gitignore = true,
  split_size_percent = 30,    -- picker only
  shell = "Auto",             -- picker only
  wsl_distro = nil,           -- picker only; falls back to agent_ui.launcher.wsl_distro
}
```

| Key | Type | Default | Notes |
|---|---|---|---|
| `editor_command` | list of string | unset (`vim`) | The editor files open in. Receives the file path as its final argument. Unset runs `vim` — or, where it is not installed, `vi`, then `nano` — through your login shell so its `PATH` applies. On Windows outside WSL, unset hands the file to the system's default application. |
| `ui` | string | `"Panel"` | `"Panel"` for the docked tree, `"Picker"` for the fzf picker in a split pane. |
| `editor_placement` | string | `"Split"` | Where the panel opens files: `"Split"` (right of the shell pane) or `"Tab"`. |
| `reuse_editor_pane` | bool | `true` | Send the next file to the vim the panel already opened in the tab (see *Opening files*). |
| `width_px` | int | `560` | Initial panel width in pixels, calibrated for a 2x display; scales with display density like `sidebar_width_px`. Dragging overrides it and is remembered. |
| `show_hidden` | bool | `true` | Show names starting with a dot in the panel. `.git`, `.svn` and `.hg` are never shown. |
| `respect_gitignore` | bool | `true` | Leave out of the panel what `.gitignore`, `.ignore` and git's exclude files leave out. |
| `editor_is_gui` | bool | `false` | `editor_command` opens its own window (VS Code, Notepad++): start it directly instead of in a split pane. Without `editor_command` the platform opener (`explorer.exe`, `start`) is always treated this way. |
| `list_command` | list of string | `{ "find", ".", "-maxdepth", "3", "-type", "f" }` | **Deprecated**, does nothing. Setting it logs a deprecation warning; it will be removed in a future release. |
| `split_size_percent` | int | `30` | Clamped to `5..=95`. |
| `shell` | string | `"Auto"` | Which shell runs the picker: `"Auto"` prefers the target pane's own distro, then Git Bash; `"Wsl"` always runs it inside WSL; `"GitBash"` demands Git for Windows. |
| `wsl_distro` | string | unset | Distro for the picker when the target pane is not a WSL pane. Falls back to `agent_ui.launcher.wsl_distro`, then nothing (Git Bash is required). |

On Windows the picker needs a POSIX shell, and none ships with the OS: a WSL
pane runs it with the pane's own distro (so an Ubuntu tab gets Ubuntu's `git`
and `fzf`), and `shell = "Wsl"` plus `wsl_distro` extends that to any tab —
useful when your projects live in Ubuntu but the tab happens to be PowerShell.
Without either, Git for Windows' `bash.exe` carries it.

When the target pane reports an SSH working directory, the picker runs locally
and lists the remote tree through `ssh` so selection can still control the
target pane through the local mux.

## Tower (experimental)

```lua
config.tower = { enabled = false }
```

| Key | Type | Default | Notes |
|---|---|---|---|
| `enabled` | bool | `false` | Lets the experimental Tower tab open. It only exists in builds made with `TGZ_TOWER=1` (see `tgz-tower/README.md`); release builds do not contain it, and this key does nothing there. |

## Agent Telemetry

```lua
config.agent_ui = {
  enabled = true,
  show_sidebar_badges = true,
  show_pane_toolbelt = true,
  enable_control_actions = false,
  auto_continue = false,
  detect_processes = true,
  copy_scrollback_lines = 20000,
  waiting_notification = false,
  toolbelt_position = "Top", -- or "Bottom"
  visible_identity_signals = 2,
  trust_visible_evidence = true,
  pulse_working_dot = true,
  pulse_period_ms = 1600,
  waiting_ack_ms = 5000, -- focus time that counts as "seen"; 0 = instant
  waiting_settles_when_seen = true, -- seen waiting rows turn grey ("ready")
  waiting_settle_after_ms = 600000, -- unvisited waits turn grey after 10 min; 0 = never
  cache_cold_after_ms = 3600000, -- snowflake + idle time after 1 h without a request; 0 = off
  ring_colors = "RedBlue", -- or "OrangeCyan", "TanSage", "BrownSlate", "Brand"
  animations = {
    enabled = true,
    unfocused = true,
    working_ring = true,
    resolve_ripple = true,
    waiting_glow = true,
    agent_enter = true,
    rail_breathe = false,
    dot_pulse = false,
    follow_reduce_motion = true,
    colors = {
      -- all optional; each falls back to the `ring_colors` preset
      ring_a = "#ff6b6b",
      ring_b = "#58a6ff",
      resolve = "#305b8c",
      waiting_glow = "#ff6b6b",
      dot_pulse = "#ff6b6b",
    },
  },
  show_stop = true,
  adapters = {
    claude = {
      enabled = true,
      label = "Claude",
      short_label = "Cl",
      color = "#db7a52",
      process_names = { "claude", "claude-code", "claude_code" },
      title_patterns = { "claude code", "claude" },
      visible_patterns = { "claude code", "claude team", "welcome to claude" },
      running_patterns = { "esc to interrupt" },
      -- Left empty: Claude's boxed `| > ` prompt is already covered by the
      -- built-in generic prompt-glyph scan.
      waiting_patterns = {},
      chrome_patterns = { "? for shortcuts", "auto mode on (shift+tab" },
      strip_patterns = { "auto mode", "token usage" },
      model_patterns = { "sonnet", "opus", "haiku" },
      resume_command = { "claude", "--resume", "{session_id}" },
      resume_latest_command = { "claude", "--resume" },
      detail_paths = { "{home}/.claude/projects/{claude_project_path}" },
    },
    codex = {
      enabled = true,
      label = "Codex",
      short_label = "Cx",
      color = "#3da37a",
      process_names = { "codex" },
      title_patterns = { "codex" },
      visible_patterns = { "openai codex", "codex cli" },
      running_patterns = { "esc to interrupt" },
      chrome_patterns = { "send q or ctrl+c to exit" },
      strip_patterns = { "tokens", "context", "approval", "sandbox" },
      model_patterns = { "gpt-5", "gpt-4" },
      resume_command = { "codex", "resume", "{session_id}" },
      resume_latest_command = { "codex", "resume", "--last" },
      detail_paths = { "{home}/.codex/sessions", "{home}/.codex/log" },
    },
    -- Gemini prints an idle hint rather than a prompt glyph; OpenCode's idle
    -- input box is featureless and agy's idle footer changes while busy, so
    -- these three built-in adapters ship waiting signals.
    gemini = { enabled = true, waiting_patterns = { "type your message" } },
    opencode = {
      enabled = true,
      -- OpenCode 1.18 prints `Working...` while busy (the older
      -- `esc to interrupt` footer is kept for older builds), and its
      -- permission dialog reads as waiting. Because the idle input box
      -- renders no glyph or placeholder, a quiet pane whose identity is
      -- strong (process/title/visible-chrome match) also reads as waiting.
      running_patterns = { "esc to interrupt", "working..." },
      waiting_patterns = { "permission required" },
      waiting_when_quiet = true,
      resume_command = { "opencode", "-s", "{session_id}" },
      resume_latest_command = { "opencode", "-c" },
      attach_command = { "opencode", "attach", "{attach_url}" },
      detail_paths = {
        "{home}/.local/share/opencode/log",
        "{home}/.local/share/opencode/storage",
      },
    },
    copilot = {
      enabled = true,
      resume_command = { "copilot", "--resume={session_id}" },
      resume_latest_command = { "copilot", "--continue" },
      detail_paths = {
        "{home}/.copilot/session-state/{session_id}",
        "{home}/.copilot/session-state",
      },
    },
    antigravity = {
      enabled = true,
      launch_command = { "antigravity" },
      process_names = { "antigravity", "antigravity-cli", "agy" },
      title_patterns = { "antigravity", "antigravity cli", "agy" },
      -- agy's processing footer is `esc to cancel`; the idle footer
      -- `? for shortcuts` flips to it while busy.
      running_patterns = {
        "esc to interrupt",
        "esc to stop",
        "ctrl+c to interrupt",
        "esc to cancel",
        "esc to interrupt generation.",
      },
      waiting_patterns = { "? for shortcuts" },
    },
    cursor = { enabled = true },
    amp = { enabled = true },
  },
  launcher = {
    enabled = true,
    default_adapter = "claude",
    cwd = "ActivePane",
    open_in = "SplitPane",
    split_direction = "Horizontal",
    split_size_percent = 50,
    tile = "SplitLargest",
    max_panes_per_tab = 4,
    remote_behavior = "ForceLocal",
    project_markers = { ".git", ".hg", ".svn", ".jj" },
    domain = nil,
    wsl_distro = nil, -- e.g. "Ubuntu": pins the distro prefer_wsl uses
    prefer_wsl = true, -- Windows default; false elsewhere
    resume_menu_sessions = 1000, -- safety cap; 0 hides the session rows
    resume_menu_max_age_days = 30, -- list sessions from the last N days; 0 = no limit
    resume_open_in = "NewTab", -- where a *resumed* session opens
    restore_last_window_sessions = 8, -- 0 hides the "Reopen last window" button
    restore_shells = false, -- also reopen plain shell panes beside the agents
    worktree = {
      enabled = true,         -- "In new worktree" in each agent's launcher submenu
      root = nil,             -- nil: beside the repo, in <repo>.worktrees/
      branch_prefix = "agent/",
    },
  },
}

config.new_tab_menu = {
  enabled = true,
  show_domains = true,
  show_shells = true,
  show_launch_menu = true,
}

config.agent_telemetry = {
  enabled = false,
  fields = {
    "Kind",
    "Model",
    "Status",
    "InputTokens",
    "OutputTokens",
    "EstimatedCost",
    -- "TotalTokens" is also accepted, but not on by default
  },
}
```

`agent_telemetry` is off by default. Its `fields` list accepts `"Kind"`,
`"Model"`, `"Status"`, `"InputTokens"`, `"OutputTokens"`, `"TotalTokens"` and
`"EstimatedCost"`; every one except `"TotalTokens"` is on by default.

`agent_ui` enables passive detection for known agent CLIs.
If a pane publishes generic agent metadata such as `agent.model` or
`agent.status` without `agent.kind`, tgzterminal treats it as an unknown
vendor-neutral agent.

| Key | Type | Default | Notes |
|---|---|---|---|
| `enabled` | bool | `true` | Master switch for detection and every agent surface. |
| `show_sidebar_badges` | bool | `true` | |
| `show_pane_toolbelt` | bool | `true` | Whether the strip exists at all. The sidebar's wrench button (see [Moving and hiding the agent toolbelt](#moving-and-hiding-the-agent-toolbelt)) only shows while this is on. |
| `enable_control_actions` | bool | `false` | Opt-in half of the control-action gate; see below. |
| `auto_continue` | bool | `false` | When an agent's turn ends on a temporary API error, type `continue` into its pane. See [Auto-continue after API errors](#auto-continue-after-api-errors). Also in Settings → Agents. |
| `show_stop` | bool | `true` | Show Stop in expanded herd rows when agent can be interrupted. |
| `detect_processes` | bool | `true` | When off, only user vars identify an agent — no process, title or visible-text detection, and therefore no inferred status. |
| `copy_scrollback_lines` | int | `20000` | Maximum **physical** rows a copy action reads, counted from the bottom of the pane buffer. Wrapped output costs several rows per logical line, which is why the previous `500` truncated real sessions. Clamped to 100000 rows per action. Lower it to capture less. |
| `waiting_notification` | bool | `false` | Off by default: short tasks end waiting for input after nearly every turn. |
| `toolbelt_position` | enum | `"Top"` | `"Top"`, `"Bottom"`. Where the strip sits until you drag it somewhere else. |
| `visible_identity_signals` | int | `2` | Distinct adapter-exclusive patterns that must agree before visible text names an agent. Clamped by how many the adapter declares. |
| `trust_visible_evidence` | bool | `true` | Whether multi-signal visible-text evidence counts as trusted for control actions. |
| `pulse_working_dot` | bool | `true` | Pulse the status dot while an agent is Running/Streaming/WaitingForInput. Historically also the single kill switch for every sidebar animation; see [Sidebar animations](#sidebar-animations) for exactly when it still is. |
| `pulse_period_ms` | int | `1600` | One pulse cycle. Clamped to `400..=6000`. |
| `ring_colors` | enum | `"RedBlue"` | Colour pair for the working-agent throbber ring and the active-tab rail gradient. `"RedBlue"` (`#ff6b6b` → `#58a6ff`), `"OrangeCyan"` (`#ff8a3d` → `#35d6d6`), `"TanSage"` (`#a97f5c` → `#7d9060`), `"BrownSlate"` (`#6e6147` → `#4a6470`), `"Brand"` (`BRAND_ATTENTION` → `BRAND_ACCENT`, this build's own pair; see [Build flavours](#build-flavours)). The settled hairline left behind after an agent resolves is derived from the cool end at 55% brightness, so it stays coherent with whichever pair is selected. |
| `animations` | table | *(absent)* | Sidebar motion switches and per-animation colour overrides. See [Sidebar animations](#sidebar-animations). |
| `dock_badge` | bool | `true` | Show a count badge on the macOS dock icon for agents waiting for input while the app is unfocused. Ignored on non-macOS platforms. |
| `track_exited_unseen` | bool | `true` | Keep agents that finished while the window was unfocused in the waiting queue with a dimmed badge until seen. **Experimental**: relies on detecting the loss of agent identity, which is less reliable than the `WaitingForInput` signal. |
| `waiting_ack_ms` | integer | `5000` | How long a waiting agent's pane has to stay focused before it counts as seen and its glow clears. Leaving sooner keeps it queued; `0` = on focus. Clicking its sidebar row or notification acknowledges immediately. |
| `waiting_settles_when_seen` | bool | `true` | Once a waiting agent has been seen (see `waiting_ack_ms`), its tab row turns from the amber "waiting" ring, label, dot and group count to a grey "ready". `false` keeps it amber until the agent's turn moves on (the behaviour before this key). |
| `waiting_settle_after_ms` | integer | `600000` | A waiting agent nobody visited counts as seen after this long: its row turns grey and it leaves the waiting queue and the dock badge. `0` = never by time. |
| `cache_cold_after_ms` | integer | `3600000` | When an agent's session has made no model request for this long, its tab row shows a snowflake and the idle time (`\u{f2dc} 1h20`) where the branch was; the branch moves after the state. The provider's prompt cache has most likely expired (Claude keeps it 5 min to 1 h), so the next message re-reads the whole context. Never shown while the agent works. Claude and Codex only (from their transcripts). `0` = off. |
| `activity_from_output` | bool | `true` | Treat a sustained burst of pane output (>=400 ms of activity, still flowing within the last 1.5 s) as evidence that the agent is working, even when its visible text shows a prompt. Ignored for the focused pane, where the output is your own keystrokes echoing back. This is what keeps the throbber — and with it the sidebar's whole repaint chain — alive while a tool call runs behind a redrawn prompt box. |
| `activity_from_subagents` | bool | `true` | Treat a working subagent as evidence that its parent agent is working. Covers what `activity_from_output` cannot see: a subagent runs inside its parent's process and may write nothing to the parent's screen for minutes. Needs `agent_ui.section.enabled`, which is what populates the herd state subagents are read from. |

Each adapter accepts `enabled`, `label`, `short_label`, `color`,
`process_names`, `title_patterns`, `visible_patterns`, `running_patterns`,
`waiting_patterns`, `waiting_when_quiet`, `chrome_patterns`,
`strip_patterns`, and `model_patterns`. It may also accept action templates:
`resume_command`, `resume_latest_command`, `attach_command`, `detail_paths`,
`launch_command`, `launch_domain`, and `tab_title`. Pattern entries
are literal case-insensitive fragments by default. Entries prefixed with `re:`
are treated as regexes, but long or invalid regexes are ignored to keep passive
detection bounded. Built-in detection defaults cover Claude, Codex, Gemini,
OpenCode, Copilot CLI, Antigravity CLI, Cursor, and Amp; partial adapter configs
merge with those defaults.

`waiting_when_quiet` (default `false`) marks a pane as waiting for input
whenever its adapter is identified but no running or waiting evidence is on
screen. It exists for adapters whose idle prompt is a featureless input box —
OpenCode draws no glyph or placeholder in-session — and is only honoured when
the pane's identity is strong (user variable, process name, title phrase or
visible chrome match). A pane that merely *displays* adapter-related text
never qualifies, and a plain shell is never affected.

`tab_title` names the tab of an agent the launcher starts (default
`"<Label> agent"`, e.g. `"Codex agent"`). It shows for as long as the agent is
the pane's foreground process and has not set a title of its own, on every
platform — Claude Code sets one almost at once, Codex and others often never
do. A program the agent runs in the foreground (an editor, say) shows its own
name meanwhile.

Action templates are argv/path arrays expanded only when the user clicks a
toolbelt action. Supported variables are `{session_id}`, `{cwd}`, `{home}`,
`{attach_url}`, and `{claude_project_path}`. TGZTerminal hides an action if a
required template value is missing, if the command is not found on `PATH`, or if
no configured details path exists. Cursor, Gemini, and Amp intentionally ship
without built-in resume/details actions; configure those fields explicitly if a
safe local CLI workflow exists on your machine.

When an agent pane is detected, the sidebar can show a compact badge and the
active pane can show a slim toolbelt. `Stop` and copy actions stay user
initiated. Copy actions read at most `copy_scrollback_lines` physical rows from
the **bottom of the pane buffer, regardless of the current scroll position**, so
scrolling up does not change what a copy returns. When older rows exist but fall
outside that window, the copied text starts with
`[… earlier scrollback not included …]`. If transcript cleanup ends up with
nothing, the raw pane text (or, failing that, the agent details) is copied
instead and the notification says which one it used. Copied text may include
terminal output or secrets printed in that range; the copy menu's
"(no secrets)" rows redact the ones [Secret Masking](#secret-masking)
recognises.

`enable_control_actions` is `false` by default. Resume, Attach and log-opening
controls require **both** an explicit opt-in — `agent_ui.enable_control_actions
= true` or the pane user variable `agent.enable_control_actions=true` — **and**
trusted identity evidence. Neither half is sufficient alone. Claude log
directories are canonicalized and must resolve under `~/.claude/projects`.
Non-Claude local session or state paths are shown as `Details` in the toolbelt.

`waiting_notification = true` enables a throttled local toast when an agent
appears to be waiting for input. It is off by default, because short tasks end
waiting for input after nearly every turn and the toast turned into noise. Clicking the notification raises the window that owns the
agent, switches to its tab and makes that exact pane active — which also counts
as acknowledging the wait, so the row's glow and the dock badge clear. The toast
is persistent for that reason: a banner that dismissed itself after a couple of
seconds could not be clicked.

The same click-to-focus applies to notifications an agent raises itself through
the `OSC 9` / `OSC 777` escape sequences, which is the better route when the
agent supports it — the notification is then posted by this terminal rather than
by whatever tool the agent shells out to.

### Sidebar animations

`agent_ui.animations` controls every moving element the sidebar draws. Each
field is optional; naming one does not require naming the rest.

| Key | Type | Default | Notes |
|---|---|---|---|
| `enabled` | bool | `true` | Master switch for all sidebar **motion**. Off leaves the sidebar completely still — no throbber, no ripple, no slide-in, no rail breathe, no dot pulse — and the window stops scheduling animation frames for it. The waiting glow survives; see below. |
| `unfocused` | bool | `true` | Keep animating while the window is not focused. Off restores upstream's focus-gated frame scheduling, so sidebar animations freeze the moment the window loses focus and resume when it regains it. Nothing else changes: the elements are still enabled, they just stop asking for frames in the background. |
| `working_ring` | bool | `true` | The arc turning around a working agent's tab ring. Off, the ring stands still as a full ring in the running colour, so a working agent still reads apart from a waiting one. |
| `resolve_ripple` | bool | `true` | One-shot swell-and-fade when an agent finishes, **and** the faint hairline it settles into afterwards. Off means a finished row is drawn exactly like an idle one. |
| `waiting_glow` | bool | `true` | Standing outline marking an agent that is blocked on you, and the slow breathing of its ring. The breathing is motion and stops with `enabled`; the outline is not. |
| `agent_enter` | bool | `true` | Slide-in played when a new agent row appears. |
| `rail_breathe` | bool | `false` | Opacity drift of the active tab's gradient rail. Off pins the rail at full opacity. Off by default: it moves without saying anything the ring does not. |
| `dot_pulse` | bool | `false` | Brightness pulse of a working agent's status dot. Additionally gated by `pulse_working_dot` — both must be true for the dot to breathe. Off by default, for the same reason. |
| `follow_reduce_motion` | bool | `true` | Hold every animation still while the system asks for reduced motion (macOS: System Settings › Accessibility › Display › Reduce motion), as if `enabled` were off. Takes effect within a second of changing the system setting. Other platforms never report it. |
| `colors` | table | `{}` | Per-animation colour overrides; see below. |

**The waiting glow survives the master switch.** It is the one element here that
is not motion: it is drawn with no phase, never asks for a repaint, and can sit
on a row for hours. It is also the only mark left saying which agent still needs
you, so turning motion off must not silently discard it. Turn it off explicitly
with `animations = { waiting_glow = false }`.

Precedence is fixed and not configurable: the throbber outranks the waiting
glow, which outranks the resolve ripple. A row never carries two of them at
once, and a spinning row hides its status dot because the ring already says the
same thing.

#### Colours

`animations.colors` accepts the same colour syntax as every other colour key —
`"#rrggbb"`, `"rgb(...)"`, or an X11/CSS name such as `"rebeccapurple"`.

| Key | Applies to | Fallback when unset |
|---|---|---|
| `ring_a` | throbber's warm arc, rail gradient start | warm stop of the `ring_colors` preset |
| `ring_b` | throbber's cool arc, rail gradient end | cool stop of the `ring_colors` preset |
| `resolve` | resolve ripple and the settled hairline | the **effective** cool end at 55% brightness — i.e. `ring_b` if you overrode it, otherwise the preset's cool stop. It is never the full-strength cool end. |
| `waiting_glow` | standing waiting outline | the effective `ring_a` |
| `dot_pulse` | colour a working status dot breathes in | the effective `ring_a` |

So overriding `ring_b` alone moves the settled hairline with it (still at 55%),
and overriding `ring_a` alone moves the waiting glow and the dot pulse with it.
Set the derived keys explicitly to break those links.

#### `pulse_working_dot` back-compat

`pulse_working_dot` predates this table. Its name says "dot pulse" but it
shipped as the master switch for every animated element, so it cannot simply be
re-scoped without re-enabling motion for people who had already turned it off.
The rule is:

- **No `agent_ui.animations` table in your config** — `pulse_working_dot`
  behaves exactly as it always did: `false` stops every sidebar animation.
- **Any `agent_ui.animations` table, even `animations = {}`** — you have opted
  into the new model. `animations.enabled` is the only master switch, and
  `pulse_working_dot` is nothing but an extra AND-gate on the dot pulse.

Writing `animations = {}` is therefore the supported way to say "I want the new
semantics and none of the old ones".

### Debugging agent status and the throbber ring

If a working agent's row is not spinning, run with the sidebar logger turned up:

```sh
WEZTERM_LOG=wezterm_gui::termwindow::render::sidebar=debug \
  ~/Applications/TGZTerminal.app/Contents/MacOS/wezterm-gui
```

Two lines per agent tell you where the chain breaks. `agent detect:` fires at
most once per pane per 500ms and reports the inferred status plus whether the
pane's screen was read at all (`visible_text_loaded=false` means status can only
ever be `unknown`). `sidebar agent row:` fires once per painted agent row and
reports the status the row saw, whether `spin` fired, the selected ring preset,
and the resolved animation `gates`. Neither line contains any pane or transcript
text — ids, enums and booleans only.

If no `sidebar agent row:` line appears while `agent detect:` reports a running
agent, the row is not finding the pane; if `spin=None` while `status=running`,
check `gates` on the same line for `working_ring: false` (see
[Sidebar animations](#sidebar-animations)).

### Program status (OSC 7501)

TGZTerminal speaks the [Program Status Protocol](https://www.superlogical.com/rex/docs/build/program-status)
(OSC 7501): a program tells the terminal whether it is idle, working, blocked
on the user (`permission`, `question`, `auth`), done or failed, as structured
records instead of leaving the sidebar to read its screen. Programs probe for
it at startup (`OSC 7501 ; ?`) and only report when the terminal answers,
which TGZTerminal now does. Claude Code reports through it (every version
checked does, 2.1.295 to 2.1.301; earlier ones were not checked). Codex 0.146
and OpenCode 1.19 do not report it; their rows keep using the heuristics below.

When a pane holds program status records, and the pane's identity is proven
(by process, user var or the agent's own chrome), the records decide its
status before any screen heuristic runs:

| Records | Row status |
|---|---|
| root `working` | running (ring spins) |
| root `blocked` | waiting for input — wins over everything below |
| a child record `working`/`blocked` | running, even with the root idle |
| root `idle`, `done` or `error` | waiting for input |

The child rule is what keeps a row spinning while a parent's background
subagents run after its own turn ended: Claude Code reports one child record
per running background agent and clears it when the agent finishes. A pane's
`agent.status` user var still has the last word. The records are status only,
never evidence for control actions (Stop, Resume, Attach).

Lifetime follows the spec: a report replaces its record, `clear` removes a
record and its children, a new shell prompt (OSC 133 `A`) drops `working` and
`blocked` records, and a full reset drops all of them. `working` and `blocked`
are also dropped when the program is gone: when the pane's own process exits,
or when the pane's shell is back in front of it (a program exiting to a shell
without shell integration sends no prompt mark). Records are not carried
over a mux-server connection, so a remote pane falls back to the heuristics.

Without program status (an older Claude, `CLAUDE_CODE_DISABLE_TERMINAL_TITLE`
set, a session read only from disk), a Claude parent stays working while a
background agent it launched has not been handed back: its transcript records
the launch (`async_launched`) and, later, the delivery (a `task-notification`).
That holds through up to 30 minutes of silence from the agent.

### Waiting-queue UX

Turning "which agent needs me?" into an inbox workflow. When a pane's inferred
status becomes `WaitingForInput`, it joins the waiting queue; an agent that
finished while the window was unfocused and never regained focus also joins
(with a dimmed badge) when `track_exited_unseen` is on.

Surfaces:

- **Collapsed rail chip** — a `● N` footer at the bottom of the sidebar rail
  while anything waits. Clicking it jumps to the oldest waiting pane. When
  nothing waits, the same chip shows a compact token total (`Σ 1.2M`) across
  this window's agent panes instead.
- **macOS dock badge** — `agent_ui.dock_badge` shows the waiting count on the
  dock icon while the app is unfocused. No-op elsewhere.
- **Rail badges** — waiting panes keep the amber attention dot; exited-unseen
  panes render dimmed.

Acknowledge is lazy: a waiting pane leaves the queue once it has stayed focused
for `agent_ui.waiting_ack_ms` (default `5000`, i.e. 5 seconds; `0` = on focus),
however you got there (keyboard, tab bar, a click into the
terminal), even before the agent's status changes. Switching away sooner leaves it
queued, so tabbing *through* a pane does not clear it. Clicking its sidebar or
rail row (or the notification) acknowledges it immediately. While you are looking
at a pane its glow is hidden either way. Re-prompts after you have looked restart
the timer cleanly. A wait nobody visits settles on its own after
`agent_ui.waiting_settle_after_ms` (default 10 minutes). Once seen or settled,
the tab row's ring, label (`ready`), dot and group count go grey too, unless
`agent_ui.waiting_settles_when_seen = false`.

The default key assignment is:

```lua
config.keys = {
  { key = "j", mods = "CMD|SHIFT", action = "CycleWaitingAgent" },
}
```

`CycleWaitingAgent` jumps to the next waiting pane in the **current window**,
ordered oldest-wait-first and wrapping around. The command palette exposes the
same action under "Cycle to next waiting agent".

### How an agent is identified

Every signal produces a candidate tagged with the strength of its evidence, and
the strongest class wins. Within a class, the candidate with the most agreeing
patterns wins. Adapter table order never decides identity: a genuine tie between
two adapters yields no agent for the weak classes, and an unnamed generic agent
for the strong ones.

| Evidence | Source | Trusted for control actions |
|---|---|---|
| `UserVar` | `agent.kind` / `agent.adapter` pane user variables | yes |
| `Process` | foreground process basename matched `process_names` | yes |
| `TitlePhrase` | a multi-word (or `re:`) `title_patterns` entry matched the pane title | yes |
| `VisibleChrome` | the adapter's own on-screen chrome, with enough agreeing signals | only if `trust_visible_evidence` |
| `TitleToken` | a single bare brand word matched the pane title | yes |
| `Metadata` | generic `agent.*` telemetry with no identity of its own | no |

`TitleToken` deliberately ranks *below* `VisibleChrome`: a pane title is prose
the user or the agent typed ("fix the amp meter bug"), while an agent's TUI
furniture is not. This is also what lets a genuine Claude Code pane be
recognized at all — it runs as `node` and titles its pane with the current task,
so its own footer is the only durable signal it has.

Pattern conventions, which the built-in defaults follow:

- **`title_patterns`** may contain bare brand tokens. The haystack is one short
  string, and matching is word-boundary — `amp` no longer fires on `example`,
  `stamp`, `&amp;`, or `/opt/amp-tools`.
- **`visible_patterns`** must be phrases or long distinctive compounds, never a
  bare brand word: the haystack is a whole screen, where words like `cursor`,
  `codex` and `openai` appear in ordinary output.
- **`running_patterns`** are printed only while that adapter is working. They
  drive the Running status and count as identity when no other enabled adapter
  claims the same string.
- **`waiting_patterns`** are printed only while that adapter sits idle at its own
  prompt. They drive the `WaitingForInput` status, and therefore the waiting
  queue, the row glow and the dock badge. Never identity: a prompt glyph is not
  a brand, and treating one as identity would badge every plain shell. They are
  consulted only after the running checks have already declined, so a busy agent
  is never read as waiting. Leave the list empty — as most built-in adapters
  do — to fall back to the built-in generic prompt-glyph scan
  (`>`, `❯`, `›`, and the boxed `│ >` form), which is what all adapters relied
  on before this key existed. Gemini (`type your message`), OpenCode
  (`permission required`) and Antigravity (`? for shortcuts`) are the built-in
  exceptions. When no pattern can exist at all — OpenCode's idle input box is a
  featureless textarea — set `waiting_when_quiet = true` instead.
- **`chrome_patterns`** are the adapter's permanent TUI furniture (footer, hint
  line). Identity only, never status.
- **`strip_patterns`** are never identity. They are deliberately short and
  generic (`tokens`, `ctx:`), which is exactly what must not badge a pane.

Visible text only names an agent when at least one `running`/`chrome` pattern
matched **and** at least `visible_identity_signals` distinct adapter-exclusive
patterns matched. A pattern claimed by more than one enabled adapter (such as
`esc to interrupt`) still drives status but carries no identity weight. This is
why displaying a log, a diff — or this project's own adapter table — does not
badge the pane.

Once established, a badge only changes on stronger evidence or after two
consecutive detections agree on a different adapter, so a pane that retitles
itself every turn does not flicker between agents. An identity is reused when a
frame finds no fresh evidence, scoped to what earned it: process and user-var
identities last as long as that anchor is unchanged, title-derived identities die
with the title they came from, and visible-text identities expire after 30
seconds and must be re-earned.

Status is inferred from the whole visible region — not a fixed tail — and a
`Running` reading is held for a 3 second grace period, because agents repaint
their spinner asynchronously and a frame caught between repaints shows neither a
marker nor a prompt.

### Agent launcher

`agent_ui.launcher` adds a sidebar button that starts a fresh agent session. It
is the left half of the launch row, just above New Tab, and, when
the sidebar is collapsed, takes the icon rail slot directly above `+`.

- Left-click launches the default agent.
- Alt-click launches it into the *other* target — see `open_in` below.
- Right-click opens a dropdown listing every installed agent, plus a sticky
  `Project root` toggle. Clicking an agent row expands it into a submenu of
  **Split pane** / **Fullscreen** / **New tab**, launching that one agent at
  the explicit target regardless of `open_in` or Alt.
- Clicking the launcher button repeatedly tiles agents into the current tab
  — see "Repeat launches" below — instead of splitting the same pane over
  and over.

Which agents appear is discovered, not configured: an adapter is offered only if
it is `enabled` and the first element of its `launch_command` resolves to an
executable. Lookup uses `PATH` first and then a fixed list of user install
directories — `~/.local/bin`, `~/bin`, `~/.claude/local`, `~/.bun/bin`,
`~/.cargo/bin`, `~/.volta/bin`, `~/.npm-global/bin`, `~/.yarn/bin`,
`/opt/homebrew/bin`, `/usr/local/bin` — because an app bundle launched from
Finder or the Dock inherits launchd's minimal `PATH`, not the login shell's, and
would otherwise miss `~/.local/bin/claude`. The resolved absolute path is what
gets spawned, for the same reason. With nothing installed the segment reads
`Agents` and only opens its menu. `launch_command` is a plain
argv with no `{...}` substitutions — the working directory is supplied by the
launcher, not baked into the command. Built-in launch commands are `claude`,
`codex`, `gemini`, `opencode`, `copilot`, `cursor-agent`, and `amp`.

`default_adapter` names the adapter used by a plain click and defaults to
`"claude"` (Claude Code). When it is set to `nil`/`""` or names an agent that is
not installed, the first installed adapter wins, which is Claude in the built-in
ordering.

`cwd` is the *initial* working-directory rule:

- `"ActivePane"` (default) — the active pane's current directory, the same OSC 7
  value a new tab would inherit.
- `"ProjectRoot"` — walk up from that directory to the nearest one containing an
  entry from `project_markers`, falling back to the pane directory when the pane
  is not inside a project.

The `Project root` row in the dropdown toggles the same setting at runtime and
persists it to `tgz-ui-state.json` in the data directory. Once you have used the
toggle, the persisted value takes precedence over the `cwd` config key — the
same behavior as the sidebar auto-hide toggle. `project_markers` entries must be
plain directory names; path-shaped entries such as `../.git` are ignored.

#### Where the agent opens

`open_in` decides the launch target:

- `"SplitPane"` (default) — split the active pane and put the agent in the new
  half, so the agent sits beside the shell it was started from. The shell keeps
  its position; the agent takes the second half.
- `"NewTab"` — open the agent in its own tab, the pre-`open_in` behavior.
- `"Zoomed"` — split in like `"SplitPane"`, then zoom the new agent pane so it
  fills the tab regardless of how many panes were already open. Un-zooming
  (`Ctrl-Shift-Z`, or `SetPaneZoomState(false)`) restores every pane that was
  there before, agents included — nothing is closed, only hidden.

Holding **Alt** while clicking inverts `"SplitPane"`/`"NewTab"` for that launch
only, so switching between the two never needs a config edit. Alt-clicking a
`"Zoomed"` launcher also falls back to `"NewTab"` — `"Zoomed"` has no
independent "other target" to invert into. The dropdown's per-agent submenu
(above) always launches at the target you click, ignoring both `open_in` and
Alt.

`split_direction` is `"Horizontal"` (side by side, default) or `"Vertical"`
(stacked), and `split_size_percent` is the share given to the agent pane,
clamped to `5..=95`. Both apply only to the *first* agent launched into a tab;
both are ignored when `open_in = "NewTab"`.

#### Repeat launches: tiling into one tab

Clicking the launcher (or a submenu's Split/Fullscreen row) a second time in
the same tab does not re-split the agent you just launched. Instead it splits
the **largest** eligible pane along its longer axis, so three clicks give an
even-ish grid rather than three ever-thinner slivers stacked on top of the
first agent. Eligible panes exclude the worktree/file-browser pane, which is
never split into.

- `tile` controls this: `"SplitLargest"` (default) picks the largest pane as
  above; `"ActivePane"` restores the pre-tiling behavior of always splitting
  whichever pane is currently focused.
- `max_panes_per_tab` (default `4`, `0` = unlimited) caps how many eligible
  panes one tab may hold. A launch that would exceed the cap opens a new tab
  instead of adding another pane. A pane whose resulting half would be too
  small to use (under roughly 40 columns or 12 rows) also falls back to a new
  tab rather than producing a sliver.
- `"Zoomed"` composes with tiling: the new agent is tiled in first, then
  zoomed. Un-zooming reveals the full tiled grid, not just the pane that was
  there before the most recent launch.

This applies no new layout engine — it is the same `SplitPane` your other key
bindings use, aimed at the largest pane instead of the active one. WezTerm's
existing pane zoom, splits, and sidebar pane rows are what make the tiled
agents navigable; nothing new is introduced to maintain them.

#### Launching from an SSH pane

`remote_behavior` decides what happens when the active pane is a session on
another machine:

- `"ForceLocal"` (default) — run the agent on **this** machine regardless. The
  remote pane's working directory names a path over there and means nothing
  here, so the agent starts in the most recently active *local* pane's
  directory instead, falling back to your home directory when the window has no
  local pane. With `open_in = "SplitPane"` the local agent still splits in
  beside the SSH pane, the same way the Worktree browser does.
- `"FollowPane"` — launch into the active pane's domain, starting the agent on
  the remote host. Use this when the agent CLI is genuinely installed there.

`ForceLocal` is the default because the agent CLI and its credentials normally
live on the workstation; following an SSH pane usually finds no binary at all.
It is checked last, so an explicitly configured `domain` (or `prefer_wsl` on
Windows) still wins — both of those already name a local target.

A pane is treated as remote when any of these hold: an `ssh://` working-
directory URL, an `ssh`/`mosh` foreground process, an ssh-shaped argv, a pane
belonging to a WezTerm SSH domain, or an OSC 7 `file://` URL whose host is not
this machine.

Unlike Resume, Attach, and Details, the launcher is **not** governed by
`enable_control_actions`. That gate exists so that evidence derived from
*detection* can never authorize acting on a session. Launching is a different
category: the argv comes only from config, never from pane titles or visible
text, and it always follows an explicit click.

#### Resuming a past session

The launcher dropdown's **Resume session** row expands into every agent
session found on disk that was used in the last `resume_menu_max_age_days`
(default 30, matching Claude Code's own transcript retention), newest first,
mixing every vendor into one list. The same list fills the sessions dropdown
below. Both dropdowns show at most 14 rows at once and scroll past that — mouse
wheel, dragging the thumb, or clicking the track to page. Clicking one starts that agent with its resume command
(`claude --resume <id>`, `codex resume <id>`, …) **in the directory the session
originally ran in** — the project-root toggle deliberately does not apply, since
a resumed session whose relative paths have moved is not much use. Placement
follows `resume_open_in` (default `"NewTab"`), so a resumed session gets the
whole tab to itself instead of splitting whatever pane is active; set
`resume_open_in = "SplitPane"` for the old behavior, and the Alt-click
inversion still swaps between the two. The new tab is named after the session
(its title, else `"<Label> resume"`) until the agent sets a title of its own;
"Reopen last window" names its tabs the same way.

Each row reads `project · description`, prefixed with `[branch]` when the session
was not on `main`/`master`. The description is Claude Code's own generated
session title where one exists, and otherwise the first thing the user actually
asked, trimmed to ten words.

- `resume_menu_max_age_days` (default `30`, `0` removes the age limit) is how
  far back the list reaches. Settable like any other key, e.g.
  `config.agent_ui.launcher.resume_menu_max_age_days = 14`; a config reload
  takes effect the next time a session dropdown opens.
- `resume_menu_sessions` (default `1000`, max `2000`, `0` hides the rows) is a
  safety cap on how many sessions are offered, whatever their age.
- `restore_last_window_sessions` (default `8`, max `25`, `0` hides the button)
  caps how many sessions one restore click may bring back.
- `restore_shells` (default `false`) also reopens the plain shell panes that
  sat beside the agents, each in its domain and folder. See below.
- `worktree.enabled` (default `true`) offers *In new worktree* for each agent.
  See [Launching in a new worktree](#launching-in-a-new-worktree).

#### Launching in a new worktree

Each agent's launcher submenu has an *In new worktree* row under *Split pane*,
*Fullscreen* and *New tab*. It opens a new tab whose first job is
`git worktree add -b <branch> <folder>` for the repository the launch would
otherwise start in (the active pane's folder, or its project root when
*Project root* is ticked). The agent then starts inside the new folder.

- The branch is `<branch_prefix><adapter>-<YYYYMMDD-HHMMSS>`, e.g.
  `agent/claude-20261229-101500`. The prefix is cut down to characters that
  are safe in a branch name; an unusable one falls back to `agent/`.
- The folder is `<repo>.worktrees/<branch with / as ->` beside the repository,
  or `<root>/<repo name>/…` when `worktree.root` is set (`~` allowed; the path
  is read by the shell the agent runs in).
- The tab is titled `<agent> · <branch>`.
- The script runs in the new pane's own shell, so a WSL distro or SSH host
  creates the worktree with its own `git`. On Windows the agent has to run in
  WSL: the Windows shell has no POSIX `sh`, and the row says so instead of
  launching.
- If the folder is not in a git repository, or `git worktree add` fails, the
  pane shows git's message and waits for Enter.

A tab whose pane sits in a linked worktree gets *Remove worktree…* in its
right-click menu. It runs `git worktree remove` in a new tab of the same
domain, then deletes the branch only if it is merged (`git branch -d`). git
refuses a worktree with uncommitted changes, and the tab says how to force it.
The row refuses while something still runs in the tab, so an agent never loses
its folder under it. The old tab closes, unless it is the window's last.

#### Restoring shells too

With `restore_shells = true`, the snapshot also records every other pane of a
window that has agents: its domain and folder. *Reopen last session* then
brings those panes back in the same tabs and splits as the agents, each
running its domain's default shell. The row's label counts them:
`Reopen last session (3 agents, 2 shells)`.

- Shells are recorded only alongside agents. A window with no agents writes
  nothing, as before, so shutting down never replaces the agents with shells.
- A tab that held only shells is not reopened.
- What ran in the pane is not restored, nor its scrollback: a shell starts in
  the folder.
- A shell whose folder is gone (checked for local and WSL panes), or whose
  domain no longer exists, is left out and counted under "folder gone".
- Builds from before this feature ignore the recorded shells and restore the
  agents.

#### Reopening the last session

The agent section header carries a `↺` button that opens a **sessions**
dropdown: the restore row on top, the recent-session list below. The same
restore row still appears at the bottom of the launcher dropdown, and the
`RestoreLastWindowAgents` key assignment (unbound by default, listed in the
command palette as *Reopen last session's agents*) does the same thing without
the mouse.

The restore rebuilds each tab as it was: agents that shared a tab come back in
one tab, split the same way (direction and roughly the same ratio). Panes that
held no agent — a shell beside one — are left out and their split closes up
around the agents. A session that cannot be reopened (still running, adapter
disabled, directory gone) is dropped from its tab the same way. Snapshots
written by older builds carry no layout, and restore one tab per session.

Nothing opens that dropdown for you. An earlier version offered it once per
process on the first painted frame; a menu that appears over the terminal
before you have asked for anything is an interruption, and the offer keeps for
as long as the snapshot does.

What one click reopens is **the windows that were open when the previous run
ended** -- not "every window of the last month". The snapshot file records one
entry per window per run, and the offer is built by taking the newest eligible
entry, then keeping only entries from that same run that were written within
five minutes of it. A terminal left up for three weeks writes entries days
apart; without that band a restore would drag back windows closed a fortnight
ago.

Retention is a separate, coarser rule: a snapshot older than **30 days** is not
offered at all. Raising or lowering that changes only how stale a restore point
may be, never how many windows a restore reopens.

An empty snapshot is never written. A window whose agents have all exited keeps
the restore point it already had -- otherwise every ordinary shutdown, whose last
painted frame sees no agents, would erase the thing the feature exists to
provide.

Only Claude Code and Codex are listed. The other adapters declare resume
commands, but none of them documents a session store this terminal could
enumerate; when one does, it slots into the same list. The scan runs on a worker
thread and is cached for ten seconds, so opening the submenu never blocks
rendering — a first open may show `Scanning…` briefly.

Session ids come from the filesystem rather than from pane output, and are
charset-checked (and refused if they begin with `-`) before reaching argv, so a
file dropped into an agent's state directory cannot turn into a command-line
flag. Because the argv still comes only from config and the row must be clicked,
this action is not gated by `enable_control_actions` either — unlike the
toolbelt's Resume button, whose session id *does* come from pane text.

#### Auto-continue after API errors

With `agent_ui.auto_continue = true`, an agent whose turn ended on a
**temporary** API error gets `continue` typed into its pane (as a bracketed
paste plus Enter, the same as the docked input sends). Retryable means
overloaded (529), a server error (500, 502, 503, 504), a timeout, a dropped
connection or a plain rate limit. A usage limit, a billing or authentication
error, or a request the API refused (400, "prompt is too long") is never
retried: it would fail the same way again.

- The first retry waits 20 seconds, then 40, then 80. After three failures in a
  row the agent is left to you, with one message saying so.
- Each failure is answered once. The count starts again as soon as the turn
  gets past the error or you type something yourself.
- Claude Code only for now: it records failed requests in its transcript
  (`isApiErrorMessage`). Other agents do not record them in a form that can be
  read.
- Typing into a pane is a control action, so it needs the same gate as Stop
  and Resume: `enable_control_actions` (or the pane's
  `agent.enable_control_actions` user var), and an agent identified by its
  process or a user var, never by screen text alone.

#### Finding agents that run inside WSL

On Windows the agent CLIs are normally installed inside a WSL distro, so they
write their session files and transcripts to the **distro's** home
(`\\wsl.localhost\<distro>\home\<user>`), not to `C:\Users\<you>`. Both scans --
the herd section and the sessions list -- therefore read one root per configured
`wsl_domains` entry in addition to the Windows home. A domain's `username`, when
set, is used directly; otherwise the distro's `/home` is listed and every child
holding a `.claude`, `.codex`, `.copilot`, `.gemini` or `opencode` directory is
taken. `/root` is probed alongside those, because a distro whose default user is
root keeps its agent state there and `/root` is not a child of `/home`. A distro
that is not running simply contributes nothing.

Two things work differently for a session found inside a distro:

- **Liveness.** The pid in the session file belongs to the distro's pid
  namespace and means nothing to Windows process APIs, so the distro's own
  `/proc/<pid>/stat` is read through the same `\\wsl.localhost\<distro>\`
  share. A missing or zombie process is dead; Claude's `procStart` is compared
  against the process start time so a reused pid is not mistaken for the
  session. Only when that share cannot be read does recency of the session file
  stand in, with a deliberately long window of **12 hours** (an agent waiting
  on you writes nothing while it waits).
- **Which pane.** WSL panes forward `WEZTERM_PANE` and `WEZTERM_UNIX_SOCKET`
  into the distro through `WSLENV`, and the agent's `/proc/<pid>/environ`
  names its pane exactly. Without that, two agents started in the same
  directory could not be told apart, stayed unbound, and neither was recorded
  for "Reopen last window".
- **Working directory.** The agent records a Linux path while the pane running
  `wsl.exe` reports a Windows or UNC one. The pane's cwd is translated back to
  the distro's view before it is compared, which is what lets a WSL agent bind
  to its pane instead of rendering detached. Two UNC shapes are handled: the
  `\\wsl.localhost\<distro>\...` share, and the `\\<machine>\...` form that a
  shell's own OSC 7 report resolves to on the Windows side.

On a native Windows agent (not inside WSL) the pid *is* checked, against the
Windows process table.

#### Launching into another domain (WSL)

On Windows, agent CLIs are usually installed inside a WSL distro rather than on
the host, so `prefer_wsl` defaults to `true` there and to `false` everywhere
else. The domain for a launch is resolved in this order:

1. the adapter's own `launch_domain`,
2. `agent_ui.launcher.domain`,
3. `prefer_wsl`, if the active pane is not already inside a distro,
4. the active pane's domain.

A configured domain name that is not registered logs a warning and falls
through to the next rule instead of failing the click. `prefer_wsl` picks the
**first registered** WSL domain — WSL reports distributions in its own order and
the "default distro" flag is not carried into the domain list, so either pin a
specific one with `domain = "WSL:Ubuntu"` or name the distro itself with
`wsl_distro = "Ubuntu"`, which also steers resume-domain resolution and the
worktree picker's WSL fallback.

```lua
agent_ui = {
  launcher = { wsl_distro = 'Ubuntu' },
  adapters = {
    -- keep one agent on the Windows side
    codex = { launch_domain = 'local' },
    -- name the tab an adapter's panes get (all platforms; a WSL pane's
    -- process tree only shows the wslhost shim, so this is what it reads)
    claude = { tab_title = 'Claude' },
  },
}
```

An agent found inside a distro is started — launched or resumed — the way a
terminal would start it: through a login, interactive `bash` (`bash -lic`),
so `~/.profile` *and* `~/.bashrc` run first, even past Ubuntu's "not
interactive, return" guard at the top of `.bashrc`. Functions defined there
(a `mvn` wrapper around Windows Maven, say) are then available to the agent
and its shell commands, just as when you run `claude --resume <id>` by hand.
A distro without `bash` falls back to `sh -l`.

Where it starts: a WSL pane only knows its directory when its shell reports it
with OSC 7; otherwise the only guess is the directory of the `wsl.exe` process
hosting it, which is always the Windows home. An agent pane started or resumed
from the sidebar never ran a shell prompt, so for such a pane the directory
recorded in the agent's own session file is used instead: the Claude button, a
new tab and a split taken from it all start where the agent runs. A WSL pane
with no usable directory and no agent starts them in `~`, like a new tab of
that distro, not in `/mnt/c/Users/<name>`.

Agents installed natively on Windows (in PowerShell or cmd, not in WSL) need
no WSL at all: turn `prefer_wsl` off so launches stay in the Windows domain.
Their sessions are read from the Windows home (`%USERPROFILE%\.claude` and
friends), which is always scanned, and a resume looks for the CLI on the
Windows `PATH` before trying any distro.

```lua
agent_ui = {
  launcher = {
    prefer_wsl = false,
    domain = 'local', -- optional: launch on Windows even from a WSL tab
  },
}
```

The working directory follows you across the domain change:

- **Windows → WSL** needs no translation. The spawn becomes
  `wsl.exe --distribution <distro> --cd <path> --exec <argv>`, and `wsl.exe --cd`
  accepts a Windows path and translates it, so `C:\Users\tim\proj` lands at
  `/mnt/c/Users/tim/proj`.
- **WSL → Windows** is translated here: `/mnt/c/foo` becomes `C:\foo`, and a
  path inside the distro becomes its UNC form,
  `\\wsl.localhost\Ubuntu\home\tim\proj`.
- **One distro → a different distro**, or between two unrelated non-WSL domains
  (local → SSH), drops the directory and lets the target domain use its own
  default, because the path has no meaning there.

Project-root mode works from a WSL pane too: because Windows cannot stat a Linux
path directly, the marker walk runs against the `\\wsl.localhost` view of the
distro and the result is mapped back before launching.

### Agent herd section

The sidebar has a collapsible **Agents** section listing agents TGZTerminal
can see, headed `Agents · N`. It merges two sources: agents detected live in
this window's own tabs/panes, and agents found by scanning each vendor's
on-disk session files (so an agent in a pane outside the current window can
still show up). The two sources are **joined**, not concatenated: a session is
bound to the pane running it by process tree (falling back to a *unique* cwd
match), so an agent visible both ways is one row, not two. A session that binds
to no pane is still listed, but it cannot be focused.

Subagents are listed under their parent and keep it working while they run:
Claude's `subagents/agent-*.jsonl` (a background agent counts until its result
is handed back, see [Program status](#program-status-osc-7501)), and
OpenCode's child sessions (a child counts while its own turn is open). An
OpenCode row also reads its turn boundary from the database: an assistant
message with `time.completed` and a `finish` other than `tool-calls` ends the
turn, and a pending `question` tool call shows the row as blocked. Permission
prompts are not stored, so those could only reach the row through program
status, which OpenCode 1.19 does not report.

Both sources are filtered before display:

- **Liveness**: a vendor session file is only shown while its process is
  still alive. A session whose process has exited is a stale leftover and is
  dropped silently — it does not linger as a phantom row.
- **Interactive only**: vendors write the same session files for processes no
  human is typing into — SDK harnesses, one-shot `-p` runs, hook children.
  These are hidden unless `show_non_interactive = true`. For Claude the
  discriminator is the session's `entrypoint` (`cli` is interactive, `sdk-cli`
  is not); vendors whose store does not record this are always treated as
  interactive.
- **Project scope**: only agents belonging to the active pane's project (the
  repo root of its working directory, or a directory nested under it) are
  shown. If the active pane's project can't be determined, the section falls
  back to showing everything rather than going blank.
- **Per-adapter opt-out**: a vendor with `agent_ui.adapters.<id>.enabled =
  false` is excluded from the disk-scanned source (live pane detection is
  already gated by the same adapter config).

```lua
agent_ui = {
  section = {
    enabled = true,      -- show the Agents section in the sidebar at all
    refresh_ms = 500,     -- how often the disk-scanned source re-reads, clamped 100..=10000
    show_non_interactive = false, -- also list SDK/headless/hook agent processes
    show_activity = true, -- transcript headline, attention, branch, subagent summary + tree
    show_tokens = true, -- token counts (transcript or pane-reported) and vendor-reported cost
    show_quota = true, -- subscription rate limits in the usage popup and the Σ button
    claude_usage_relay = true, -- read Claude's limits through its statusLine (see below)
    sort_attention_first = true, -- surface blocked/waiting agents at the top of the list
    finished_subagents_keep_ms = 3600000, -- how long finished subagents stay in the tree; 0 = all
  },
}
```

The section header reads `Agents · N` (or `Agents · N · M⚠` when `M` agents
need attention). Scroll the list with the mouse wheel when it is taller than
the section. **Left-click** the header collapses it; **right-click** toggles
between the current-project view and `· all` (every project's agents). Click a
row to focus its pane, or the chevron to expand it.

**Usage popup.** The `Σ` button in the section header (left of the sessions
button; dropped first when the header is narrow) opens a panel with:

- **subscription limits** (with `show_quota`, see below): a card per vendor
  with a bar per rate-limit window, how much of it is used and when it
  resets (`47% · 2h 13m`). Claude first, then Codex;
- **OpenCode spend**: its own cost and token totals for today and the last
  7 days, from `opencode.db` (a session counts whole on any day it was
  updated);
- every open session and its tokens, largest first, with a total, and its
  cost where the agent reports one;
- **Today** and **Last 7 days**, across all Claude Code, Codex, OpenCode,
  Gemini CLI and Copilot CLI sessions on this machine and in its running WSL
  distros, open or not;
- a line for any other agent running that has nothing to count, so it is not
  mistaken for one the popup missed (`Antigravity · no usage data on disk`).
  Copilot only records its totals when a session ends, and says so until then;
- a bar per day, stacked by vendor. Click it to open the
  popup into a full chart in place: an axis with round-number gridlines, a
  date under the bars, buttons for 7, 14 and 30 days, and a line naming the
  day under the pointer (its total, and the split per vendor when several
  were used) or, with no day pointed at, the span's average and busiest day.
  The `^` button, or closing the popup, folds it back.

The per-day figures are worked out from the timestamps in the agents' own
transcripts. Nothing is recorded for it, so there is no history file to manage.

- **Indexed in the background.** Twenty seconds after launch the transcripts
  written to in the last 30 days are read once on a background thread, shared
  by every window. After that a refresh (every 5 minutes, or every 20 seconds
  while the popup is open) only checks each file's size and reads what was
  appended. The cost follows how much the agents wrote since the last refresh,
  not how many are open. `show_tokens = false` switches it off.
- **How far back.** As far as the transcripts go, 30 days at most. Claude Code
  deletes its own transcripts after 30 days unless `cleanupPeriodDays` in
  `~/.claude/settings.json` says otherwise.
- **Counted once.** A message repeated across a transcript's records, or
  copied into a resumed session's file, is counted a single time. A resumed
  Codex session does not recount the total it inherited.
- OpenCode sessions count in the open sessions list but not in the per-day
  figures.

**Subscription limits.** The `Σ` button shows how much of the window
closest to its limit is used (`Σ 28%`) and fills from the left in a light
red as far: of Claude's windows if any is still running, else of Codex's.
The red is at full strength from 85%. When the header is too narrow for the
percentage the button falls back to a bare `Σ`. In the popup the bars turn
from the accent colour towards the attention colour past 60%. A
window whose reset time has passed shows as `reset` with an empty bar until
the vendor reports the new one, on the next turn. Nothing is read with your
credentials and nothing is sent anywhere.

- **Codex**: read from the `rate_limits` Codex writes into its own rollout
  files on every turn (`~/.codex/sessions`), so it needs no setup. The card
  shows the plan and the five-hour and weekly windows. A plan or model that
  reports no window shows no Codex card.
- **Claude**: Claude Code only hands its rate limits to its **status line**
  command (Pro and Max accounts, after a session's first reply), so
  TGZTerminal connects a usage relay by default (`claude_usage_relay`),
  as soon as it finds Claude's config directory. It
  1. copies `~/.claude/settings.json` to `settings.json.bak` and saves your
     current `statusLine` setting beside TGZTerminal's state files;
  2. writes `claude-statusline-relay.sh` there: a POSIX `sh` script that
     stores each payload in `claude-statusline.json` and then runs your
     previous status line command with the same input, so your status line
     looks exactly as before;
  3. points `statusLine.command` at the script (keeping `padding` and
     `refreshInterval`).

  The first connect is announced in a notification; later launches find it
  in place and stay quiet. The last payload is kept, so the limits show as
  soon as the terminal starts, marked with how old they are. If another tool
  rewrites `statusLine`, the relay wraps the new command once per change of
  the file and never fights it in a loop; an unreadable `settings.json` is
  left alone. `claude_usage_relay = false` puts the saved setting back and
  removes the script on the next scan. `CLAUDE_CONFIG_DIR` is honoured. If you had no status
  line, the relay prints the model name, and Claude Code then hides the
  keyboard hints in its footer, as it does for any status line. To keep your
  settings untouched instead, make your own status line script save its
  input to the same file, e.g. as its first line:
  `input=$(cat); printf '%s' "$input" > "$HOME/Library/Application Support/wezterm/claude-statusline.json"`
  (TGZTerminal's data directory: `~/Library/Application Support/wezterm` on
  macOS, `~/.local/share/wezterm` on Linux; flavoured builds name the file
  `claude-statusline-<flavour>.json`).
- On Windows, each home with a `~/.claude` inside a **running WSL distro** gets
  its own relay, connected the same way: in that distro's `settings.json`, with
  its script and sample in the distro's `~/.local/share/wezterm`. Stopped
  distros are never read or booted, and setting `claude_usage_relay = false`
  disconnects each one the next time it runs. Sessions already running may need
  a restart to pick up the status line. For Claude Code on Windows itself the
  relay connects only when Git Bash is installed; otherwise the popup says
  `limits need Git Bash`. Agents on SSH hosts are not covered.
- `show_quota = false` hides the cards and the button's percentage and
  stops reading the relay's file. The relay itself follows
  `claude_usage_relay` alone.

**Where the token counts come from.** With `show_tokens` on, an expanded row
shows `tokens: in X · out Y`, and a collapsed row adds a compact total after
the project name (`api · 1.2m`). When the sidebar is too narrow for both, the
total alone is shown (`1.2m`). The numbers are read locally
from the agent's own session files: Claude Code and Codex transcripts, and the
OpenCode database. An agent can also report them itself through the
`agent.input_tokens` / `agent.output_tokens` user vars. Other agents show no
count.

- `in` is what the session sent that was **not** served from the prompt cache
  (for Claude: fresh input plus cache writes, which in practice means cache
  writes, since its transcripts record fresh input as a placeholder of a few
  tokens; for Codex: input minus cached input). Cache reads are left out on purpose — a long session re-reads its
  whole cached context every turn, and that would bury the figure.
- `out` is the model's output tokens as the transcript records them. Claude
  Code's transcripts are reported to leave thinking tokens out of this
  figure, so treat it as a floor.
- These are the transcripts' own figures, good for comparing sessions and
  days. They are not a bill.
- A **cost** is shown only where the agent reports one (OpenCode, or the
  `agent.cost` user var). TGZTerminal ships no price list and does not turn
  tokens into money.
- The model name and elapsed time on the status line come from the same files,
  so they now appear for Codex as well as Claude.

Expanded rows show status, project root, the latest activity headline, a flat
indented **subagent tree**, and action buttons. Available actions: `Focus`,
`Resume` (detached sessions), `Attach`, `Logs`, `Stop`, `Log` (full-screen
activity log overlay — press `r` to refresh, `q`/Esc to close), `Copy Id`, and
`Transcript` (reveal the session directory in the file manager).

**Keyboard navigation:** bind `ActivateAgentSection` (e.g.
`CTRL|SHIFT|a`) to enter navigation mode; `↑`/`↓` move the cursor,
`Enter`/`←` focus the selected agent, `Space`/`→` expand it, `m` opens the
row's menu (Stop, Logs, Transcript, …), `Esc` exits.

### Sidebar from the keyboard

Everything the sidebar's buttons do has a key assignment, each one is in the
command palette, and most have a default key (`CMD|SHIFT` on macOS, the same
letters with `SUPER|SHIFT` elsewhere, where the desktop may claim some of them
first). Your own `config.keys` entries win over these.

| Action | Default | Does |
|--------|---------|------|
| `ToggleSidebarAutoHide` | `CMD|SHIFT|b` | Pins the sidebar open or lets it collapse to its rail. |
| `FocusSidebarSearch` | `CMD|SHIFT|f` | Puts the keyboard in the tab search field. |
| `FocusSidebar` | `CMD|SHIFT|e` | Puts the keyboard on the sidebar's tabs and buttons; see below. |
| `TogglePaneToolbelt` | `CMD|SHIFT|l` | Shows or hides the agent toolbelt. |
| `LaunchDefaultAgent` | `CMD|SHIFT|a` | Starts the default agent, as the agent button does. |
| `LaunchAgent 'claude'` | none | Starts the agent with that adapter id. |
| `ShowAgentLaunchMenu` | `CMD|SHIFT|g` | Opens the agent launch menu. |
| `ShowNewTabMenu` | `CMD|SHIFT|n` | Opens the shell/domain menu of `+ New Tab`. |
| `ShowSessionsMenu` | `CMD|SHIFT|r` | Opens the recent sessions menu. |
| `ShowUsageMenu` | `CMD|SHIFT|u` | Opens the usage popup. |
| `ToggleAgentHerdView` | `CMD|SHIFT|o` | Agents section: this project / all projects. |
| `CustomizeSidebarButtons` | none | Rearrange the footer's buttons by dragging. |
| `ShowSettings` | `CMD|,` | Opens the Settings tab. |
| `ShowSshHostMenu` | `CMD|SHIFT|h` | Opens the SSH host menu, ready to type a filter. |
| `ShowTabColorPicker` | `CMD|SHIFT|k` | Opens the colour picker for the active tab. |
| `SetTabColor { color = '#rrggbb' }` | none | Colours the active tab; `SetTabColor {}` clears it. |
| `CycleWaitingAgent` | `CMD|SHIFT|j` | Jumps to the next waiting agent; says so when none is waiting. |
| `ActivateAgentSection` | `CTRL|SHIFT|a` | Keyboard navigation of the Agents section. |
| `OpenFileBrowser`, `ToggleDiffPanel`, `ToggleSecureKeyboardEntry` | none | The view strip's Worktree, Changes and lock toggles. |

`LaunchAgent` takes an adapter id, so it has no default; bind it yourself:

```lua
config.keys = {
  { key = 'c', mods = 'CMD|ALT', action = wezterm.action.LaunchAgent 'codex' },
}
```

**Moving through the sidebar.** `FocusSidebar`, or `Tab` / `↓` in the tab
search field, puts the keyboard on the sidebar itself, starting at the first
tab. `Tab` / `Shift+Tab` (or `↓` / `↑`) walk every control top to bottom: the
tabs, the `Σ` and sessions buttons, the footer's toggles and buttons and
`+ New Tab`. `Enter` or `Space` acts on the focused one as a click would;
opening a tab or the search field hands the keyboard to it. `Esc`, any other
key or any click gives the keyboard back to the terminal, which never loses
`Tab` otherwise. The focused control carries a ring in
`sidebar_colors.focus_ring`, as do the row the arrow keys are on in a menu,
in the Agents section and in Settings.

While any sidebar menu is open, `↑`/`↓` move over its rows, `Enter` picks the
selected row and `Esc` closes the menu. A menu opened from the keyboard appears
at the button that opens it with the mouse. A bound shortcut is also shown in
that button's tooltip.

### New-tab dropdown

`new_tab_menu` controls the menu behind the sidebar's `+ New Tab` button: a
small picker of the shells and domains available on this machine. A left-click
on the button opens a tab as before; a right-click (or Ctrl+click on macOS)
opens the picker, whose last row, `Launcher…`, opens WezTerm's full launcher
overlay. There is no separate chevron button.

The list is grouped, with a divider between groups:

- **Shells** (`show_shells`) — discovered, not configured. On Windows:
  PowerShell, PowerShell 7, Command Prompt, and Git Bash, each shown only if
  present. On macOS and Linux: the entries in `/etc/shells` that exist and are
  executable.
- **Domains** (`show_domains`) — every registered spawnable domain, including
  each WSL distro and any SSH or mux domain. A `WSL:Ubuntu` domain is listed as
  `Ubuntu`.
- **`launch_menu`** (`show_launch_menu`) — your own entries. Entries with no
  `args` are skipped, since the plain `+` button already covers the default
  shell.

Picking a row carries the current directory into the new tab using the same
translation rules as the agent launcher above. When the list would be empty
(or `new_tab_menu.enabled = false`), a right-click opens the launcher overlay
directly.

Telemetry field names are vendor-neutral. Provider names may be supplied by user
configuration or pane metadata, but the public UI contract is based on generic
agent fields rather than hard-coded provider products.
When enabled, the sidebar reads pane user variables named `agent.kind`,
`agent.model`, `agent.status`, `agent.input_tokens`, `agent.output_tokens`,
`agent.total_tokens`, `agent.cost`, and `agent.estimated_cost`. Underscore
forms such as `agent_model` are accepted as a compatibility fallback.

## Pane Toolbelt (shell & ssh Copy)

```lua
config.pane_toolbelt = {
  shell_copy = true,
}
```

Every tab gets a `Copy` control on its **sidebar tab row**, left of that row's
`×`. It behaves the same on every platform:

| Tab | Left click | Right click (ctrl+click on macOS) |
| --- | --- | --- |
| Shell or ssh | `pane_toolbelt.shell_copy_click`: out of the box `Copy pane (no secrets)` | Opens the menu |
| Agent | `pane_toolbelt.agent_copy_click`: out of the box `Copy conversation (no secrets)` | Opens the agent copy menu (conversation, Markdown, last message, agent details) |

| Key | Type | Default | Meaning |
|---|---|---|---|
| `pane_toolbelt.shell_copy_click` | enum | `"PaneNoSecrets"` | What a left click on a shell pane's Copy icon copies: `"PaneNoSecrets"`, `"LastOutputNoSecrets"`, `"Pane"`, `"LastOutput"`, `"LastCommandAndOutput"`. Also in Settings → Privacy. |
| `pane_toolbelt.agent_copy_click` | enum | `"ConversationNoSecrets"` | The same for an agent pane (tab row and toolbelt): `"ConversationNoSecrets"`, `"LastMessageNoSecrets"`, `"Conversation"`, `"LastMessage"`, `"Markdown"`, `"Summary"`. Also in Settings → Privacy. |

A plain (not "no secrets") choice copies unredacted only when the agent was
identified by its process or an `agent.*` user var. One identified only by its
title or by text on screen is always copied with secrets redacted, since any
program can print those.

With `secret_masking.redact_copy_actions = true` every Copy row already leaves
secrets out, so the menu does not repeat them as "(no secrets)" rows. The menu's `Copy conversation` row is always plain, unless
`secret_masking.redact_copy_actions` redacts it. A tab whose focused pane is a
shell copies as a shell, even when another pane in that tab runs an agent.

A successful copy confirms itself in place. The tab row's Copy icon, and the
agent toolbelt's `Copy` button, turn into a checkmark that draws itself in,
holds for about a second, then fades back. A copy started from one of these
controls (or its menu) shows a toast only when nothing was copied or when
secrets were redacted. Copies from the `CopyLastCommandOutput`,
`CopyLastCommandWithOutput` and `CopyPaneScrollback` key assignments still
toast every time.

The agent behaviour also applies when `agent_ui.show_pane_toolbelt` is off, since
that switch is about the floating strip. It is drawn on every eligible row at rest, the same way
the `×` is — a control you have to find before it will show itself is not one
anybody finds. Hovering it adds a rounded button behind the glyph; that box is
centred in its own slot rather than pushed against the `×`.

It is deliberately **not** a floating button over the pane. There is no position
on a full terminal grid where a box is not sitting on somebody's output — a
right-hand prompt, a column of timestamps, the tail of a long line — and a
control that hides from the content it overlaps is a control you cannot find.
Agent panes additionally keep their floating strip for `Stop`, `Attach`,
`Resume`, `Details` and `Input`/`Compose` — it is the only mouse path to
`Stop` — but not for Copy, which sits on the tab row like it does for every
other tab.

It stays at every sidebar width where its button fits: when the sidebar is
narrow, the tab title is shortened instead. The one case where the icon is
absent, deliberately:

- **The sidebar is collapsed** to the icon rail. A rail tile is ~40px and
  already carries the active-tab bar and the agent status dot.

| Key | Type | Default | Notes |
| --- | --- | --- | --- |
| `shell_copy` | bool | `true` | Show the Copy icon on tab rows whose pane has no detected agent. |

The menu on a shell or ssh tab starts with these rows, and the
["(no secrets)" rows](#copy-menu-no-secrets-rows) follow them:

| Row | Copies |
| --- | --- |
| Copy last output | The most recent command's output, without the command line. |
| Copy last command and output | The command line together with its output. |
| Copy pane | The pane's scrollback, capped as below. |

### Exact vs guessed

Command boundaries come from **OSC 133** semantic marks, which a shell emits
once it sources shell integration (`wezterm.sh`, shipped inside the app bundle
at `Contents/Resources/wezterm.sh`). With those marks the copy is exact.

The marks are recorded from the byte stream as it arrives, so they work for
`ssh` typed into an ordinary pane too — provided the **remote** shell sources
shell integration.

Without marks nothing is refused: the boundary is instead *guessed* from the
last prompt-shaped line, and the notification says so in those words. A guessed
boundary can be wrong, which is exactly why it is labelled rather than presented
as exact. Sourcing shell integration on the host in question is the fix.

Full-screen programs (vim, less, htop) have no prompts and no meaningful "last
command", but the icon stays put while one is running: it is on the sidebar, not
over the program, and `Copy pane` is still worth having. A guessed "last command"
boundary on the alternate screen is labelled as guessed, as everywhere else.

### Scrollback cap and secrets

All three actions read at most `agent_ui.copy_scrollback_lines` physical rows
from the **bottom of the pane buffer, regardless of the current scroll
position** — the same rule, and the same knob, as the agent copy actions
described above. When older rows exist but fall outside that window, the copied
text starts with `[… earlier scrollback not included …]`.

As with any copy action, **copied text may include terminal output or secrets
printed in that range.** The copy menu's "(no secrets)" rows replace the secrets
[Secret Masking](#secret-masking) recognises with `[REDACTED]` and the
notification says how many; `secret_masking.redact_copy_actions = true` makes
every copy action do that.

### Keybindings

No chords are bound by default; the three actions are in the command palette and
the Edit menu, and can be bound explicitly:

```lua
config.keys = {
  { key = 'o', mods = 'SUPER|SHIFT', action = wezterm.action.CopyLastCommandOutput },
  { key = 'y', mods = 'SUPER|SHIFT', action = wezterm.action.CopyLastCommandWithOutput },
  { key = 'p', mods = 'SUPER|SHIFT', action = wezterm.action.CopyPaneScrollback },
}
```

These work on any pane, agent panes included — the text is just text, and the
notification still reports how the boundary was found.

### Why this is not under `agent_ui`

A Copy control on a plain shell is not an agent surface. Someone who sets
`agent_ui.enabled = false` to switch off agent awareness should keep it, and
someone who switches off `agent_ui.show_pane_toolbelt` should lose the agent
strip without gaining one on every shell. The scrollback cap
(`agent_ui.copy_scrollback_lines`) is still shared, because it is a statement
about how much output a copy may reach, not about agents.

`agent_ui.toolbelt_position` no longer has anything to say here: it places the
agent strip, and the plain-pane control is not placed over a pane at all.

## Moving and hiding the agent toolbelt

The floating strip on an agent pane (`• Claude agent sonnet  Stop  Input …`) can be
moved and switched off at runtime:

- **Drag** its dot or label to move it. The buttons stay buttons: a drag has to
  start on the part of the strip that is not one. The strip stays entirely on its
  pane, and is drawn above the Changes panel, so it can be parked anywhere.
- **Double-click** the dot or label to put it back where `toolbelt_position`
  places it (which also keeps clear of a floating Changes panel again).
- The **wrench button** beside the Changes (diff icon) button in the sidebar shows or
  hides the strip. It sits in the footer's view strip and in the collapsed
  rail; a strip too narrow for every toggle drops the lock first, then the
  wrench. Hiding the strip does not touch the sidebar's Copy icon.

There is one position for every agent pane, kept as the distance from the pane's
top-right corner, so it carries across panes of different sizes. Both the
position and the hidden state are remembered across restarts in the UI state
file (`tgz-ui-state.json` in the data directory), not in your Lua config, because
`agent_ui` is a nested table and a runtime override of one key in it would replace
the whole table.

## Secret Masking

Hides token-shaped strings — API keys, access tokens, passwords in URLs — in
terminal panes, and strips them from the copy menu's "(no secrets)" rows. On by
default; to turn it off:

```lua
config.secret_masking = { enabled = false }
```

All keys:

```lua
config.secret_masking = {
  enabled = true,
  mask_on_screen = true,
  redact_copy_actions = false,
  reveal_on_hover = true,
  builtin_patterns = true,
  patterns = {},
}
```

| Key | Default | Meaning |
|---|---|---|
| `enabled` | `true` | Master switch. `ToggleSecretMasking` overrides it for one window until that window closes. |
| `mask_on_screen` | `true` | Paint recognised secrets as `•`. Only the painting changes: the pane's real text is untouched, so selection, search and a plain copy still see it. |
| `redact_copy_actions` | `false` | Also replace recognised secrets with `[REDACTED]` in the plain pane Copy actions (the agent copy menu, `CopyLastCommandOutput`, `CopyLastCommandWithOutput`, `CopyPaneScrollback`). The notification reports how many were redacted. |
| `reveal_on_hover` | `true` | Show a masked secret while the pointer is over it. A secret wrapped across rows is revealed as a whole. Set to `false` when screen sharing. |
| `builtin_patterns` | `true` | Use the built-in rules listed below. |
| `patterns` | `{}` | Extra regular expressions ([Rust `regex` syntax](https://docs.rs/regex/latest/regex/#syntax)). If a pattern has a capture group, group 1 is the part that is hidden; otherwise the whole match is. A pattern that does not compile is logged and skipped. |

The built-in rules recognise two kinds of thing.

**Strings with a shape of their own:** AWS access key ids, GitHub and GitLab
tokens, Slack tokens, Stripe live keys, `sk-…` API keys, Google API keys, JSON
web tokens, `Bearer <token>`, the password in `scheme://user:password@host`,
and the body of a PEM private key.

**Values given a telling name**, in English or German, matched without regard
to case:

| The name contains | Value is hidden |
|---|---|
| `password`, `passwd`, `passphrase`, `passwort`, `kennwort`, `secret`, `geheimnis`, `geheim`, `zugangscode` | at any length |
| `token`, `api_key`, `access_key`, `private_key`, `credential(s)`, `schlüssel`, `schluessel`, `zugangsdaten` | from 8 characters up |

The second row has a minimum because those words are also everyday labels
(`tokens: 5000`). The name may be part of a longer one (`DB_PASSWORT`,
`client_secret`, `Geheimschlüssel`), and the value is recognised in these
forms:

| Form | Example |
|---|---|
| `NAME=value`, no spaces | `DB_PASSWORT=abc`, `--token=abcdef123456` |
| quoted value | `passwort = "abc"`, `api_key: 'abcd1234efgh'` |
| `name: value` at the end of a line | `Kennwort: abc` |
| a flag and its argument | `--password abc`, `--passwort abc` |

Not matched, so that source code is not blanked out: an unquoted value after
` = ` with spaces (`let password = input;`), a value followed by `)`
(`connect(password=password)`), and a password with no name next to it.

```lua
-- Also hide internal ticket ids, and only the value of `corp_id=...`
config.secret_masking = {
  enabled = true,
  patterns = { [[\bTKT-\d{6}\b]], [[corp_id=(\w+)]] },
}
```

### Copy menu: "(no secrets)" rows

The menu of the sidebar tab-row Copy icon (right click) ends with two rows that redact recognised secrets **even when `enabled` is
`false`**:

| Pane | Rows |
|---|---|
| Agent | `Copy conversation (no secrets)`, `Copy last message (no secrets)` |
| Shell / ssh | `Copy pane (no secrets)`, `Copy last output (no secrets)` |

They copy exactly what the row of the same name copies, then replace each
recognised secret with `[REDACTED]`. The notification says how many were
redacted, or `no secrets found`. They use the same rules as everything else
here (`builtin_patterns` and `patterns`).

They are shown by default. Only with `enabled = true` and
`redact_copy_actions = true` does every row in the menu already redact, and
then these two are hidden.

### What a plain copy does

**A plain selection copy is never redacted** — `CopyTo`, copy on mouse release,
QuickSelect and copy mode all copy exactly what the pane holds, masked on screen
or not. To copy a selection without its secrets, use `CopyRedactedTo`, which
works whether or not `enabled` is set:

```lua
config.keys = {
  { key = 'c', mods = 'SUPER|SHIFT', action = wezterm.action.CopyRedactedTo 'Clipboard' },
  { key = 'm', mods = 'SUPER|SHIFT', action = wezterm.action.ToggleSecretMasking },
}
```

Both actions are in the command palette and the Edit / View menus; neither has
a default key.

### Limits

Masking is pattern based and best effort. It hides the shapes it knows; a secret
in any other shape is shown and copied as-is, so do not treat it as a guarantee.
In particular:

- A password you type at a prompt is not echoed by the program asking for it, so
  there is nothing on screen to mask.
- A private key's body is recognised by its `BEGIN … PRIVATE KEY` line. Once that
  line is more than 48 rows above the top of the view, the rest of the body is no
  longer masked on screen (copied text is not affected by this).
- Text an application puts on the clipboard itself (OSC 52) is not redacted.
- Nothing matched is ever written to the log.

## Secure Keyboard Entry (macOS)

While Secure Keyboard Entry is held, macOS stops passing what you type to other
processes' event taps and global keyboard monitors: keyloggers, input-monitoring
tools, text expanders. Terminal.app, iTerm2 and Ghostty offer the same switch.

It is held only while a TGZTerminal window has focus, and in two cases:

- **Pinned:** you switched it on with *TGZTerminal ▸ Secure Keyboard Entry* (a
  checkmark shows it is pinned), the lock button in the sidebar, or the
  `ToggleSecureKeyboardEntry` action. The pin is app-wide and survives restarts.
- **Automatically**, at a password prompt: when the focused pane's terminal has
  local echo off and canonical input on, as for `sudo`, `ssh`'s own password
  prompt, `gpg` or `passwd`. It is released as soon as the prompt ends.

```lua
-- default: engage automatically at password prompts
config.macos_secure_keyboard_entry_auto = true
-- bind the manual toggle
config.keys = {
  { key = 'S', mods = 'CMD|SHIFT', action = wezterm.action.ToggleSecureKeyboardEntry },
}
```

The sidebar lock (beside the Changes button and the wrench, or at the top of the bottom stack in
the collapsed rail) is lit whenever secure input is held, pinned or automatic.
Clicking it flips the pin. On a very narrow sidebar the lock gives way first; the
menu item still works. Changing focus to another app always releases it.

Check who holds secure input with:

```sh
ioreg -l -w 0 | grep -o '"kCGSSessionSecureInputPID"=[0-9]*'
```

Limits:

- Only one process at a time can usefully hold it. While TGZTerminal holds it,
  other apps' global hotkeys (Alfred, Raycast), text expansion and some password
  manager autofill stop working. That is why it is released whenever the window
  loses focus.
- It does not protect against root, screen capture, or anything that reads the
  terminal's pty directly.
- Automatic mode only sees prompts on this machine's pty. A `sudo` prompt on the
  far side of an `ssh` session, or in a pane attached to a mux server, is not
  detected (the local pty is in raw mode); pin it on for those.
- macOS only. On Linux under Wayland, other clients cannot read your keystrokes
  in the first place; X11 and Windows have no equivalent switch.

## Rich Input Composer

```lua
config.rich_input = {
  enabled = false,
  agent_panes_only = true,
  show_send_preview = true,
  require_confirm_for_multiline = false,
  history_limit = 100,
  docked = false,
  dock_rows = 3,
}
```

`rich_input` adds an optional multiline input composer that opens as a
bottom-anchored overlay. It is intended for composing long prompts, pasted
text, and path references before sending them to an agent CLI. It is `false`
by default and adds no behavior until enabled.

| Key | Default | Meaning |
| --- | --- | --- |
| `enabled` | `false` | Master switch for the composer. |
| `agent_panes_only` | `true` | Only open when the active pane is a detected agent pane. |
| `show_send_preview` | `true` | Show a `[N lines, M chars]` summary of what will be sent. |
| `require_confirm_for_multiline` | `false` | Require a second submit press to send multiline content. |
| `history_limit` | `100` | Maximum previous submissions kept for recall. |
| `docked` | `false` | Enable the Warp-style docked input strip, activated per agent pane via the toolbelt **Input** button or `ToggleDockedInput` (see below). |
| `dock_rows` | `3` | Visible content rows reserved for the docked strip when shown (clamped 1–12). |

The composer has no default key binding. Bind the `ActivateComposer` action to
open it, for example:

```lua
config.keys = {
  { key = 'Space', mods = 'CTRL|SHIFT', action = wezterm.action.ActivateComposer },
}
```

When `rich_input.enabled = true`, the agent pane toolbelt also shows a **Compose**
button. Clicking it toggles the composer open/closed for that pane,
so no key binding is required. The button honors the same gating as
`ActivateComposer` (`agent_panes_only`), and the toolbelt only appears on detected
agent panes.

Composer key handling while the overlay is open:

| Key | Action |
| --- | --- |
| `Ctrl+Enter` | Send the buffer to the active pane, then submit (sends `Enter`). |
| `Enter` / `Shift+Enter` | Insert a newline. |
| `Esc` | Close without sending. |
| `Backspace` / `Delete` | Edit the buffer. |
| Arrows / `Home` / `End` | Move the cursor. |
| `Alt+Up` / `Alt+Down` | Recall previous / next submission from history. |
| `Ctrl+U` | Clear the buffer. |
| `Alt+D` | Insert the active pane's working directory as a plain path. |
| `Alt+S` | Insert the current terminal selection. |
| Paste | Pasted text is normalized (CRLF → LF) and inserted into the buffer. |

### Sending semantics and safety

On submit the composer sends the buffer as a bracketed paste followed by a
single carriage return, so multiline content and embedded control characters
are delivered safely and the CLI's own permission and approval flows stay in
control. The composer never attaches hidden file contents: `Alt+D` and `Alt+S`
insert plain text references (a path or the current selection) that remain
visible and editable before you send. When the composer is closed, terminal
input is unchanged.

To add file paths from the Worktree panel, select them and pick **Add Path
to Input** from its right-click menu (docked strip only; see *Right-click
menu* in the Worktree section).

### Docked input strip (Warp-style)

Set `rich_input.docked = true` (with `enabled = true`) to make a Warp-style
multiline input strip available on **agent CLI panes**. The strip is **not**
persistent chrome and is **not** shown by default: it appears only after you
activate it, and only on detected agent panes.

Activate it in one of two ways, both agent-only:

- Click the **Input** button in the agent pane toolbelt (it replaces the
  "Compose" button when `docked = true`). The toolbelt only appears on detected
  agent panes, so the button — and therefore the strip — is unavailable
  elsewhere.
- Press `Ctrl+Shift+Space` (the `ToggleDockedInput` action, bound by default)
  while an agent pane is active. On a non-agent pane the key does nothing.

Toggling activates the strip for that pane and focuses it; toggling again hides
it. When shown, it reserves `dock_rows` rows (plus a header and hint line) from
that pane's viewport, so the terminal becomes that many rows shorter. The
reservation is fixed (it does not grow while you type); content beyond
`dock_rows` scrolls internally.

While the strip is shown:

- Keystrokes edit it: `Ctrl+Enter` sends the buffer to the pane (bracketed paste
  + `Enter`) and keeps focus for the next prompt, `Enter` inserts a newline,
  `Esc` releases focus back to the terminal (the strip stays shown). Arrows,
  `Home`, `End`, `Backspace`, `Delete`, `Ctrl+U` (clear), `Alt+Up`/`Alt+Down`
  (history), `Alt+D` (cwd) and `Alt+S` (selection) behave as in the overlay
  composer.
- Click inside the strip to focus it; click the terminal above it to release
  focus. While unfocused, terminal input is completely unchanged.

The toolbelt requires `agent_ui.enabled` and `agent_ui.show_pane_toolbelt`
(both on by default). Split panes: one strip is drawn, across the bottom of
the window, for the active pane, but each pane keeps its own draft and history
position. Switching panes swaps the draft rather than carrying half-typed text
into another agent; switching a pane's strip off discards its draft.

While the strip is focused, a bound paste shortcut (`PasteFrom`, e.g. `Cmd+V`)
pastes into the strip rather than the pane.

## Changes Panel (diffs beside a pane)

```lua
config.diff_panel = {
  enabled = true,
  position = "Right",      -- or "Left"
  default_mode = "Session", -- or "All"
  raised_mode = "Wrap",    -- or "Float", "Auto", "Reserve"
  avoid_input = false,     -- true: a raised panel rises above a growing prompt
  long_lines = "Wrap",     -- or "Scroll", "Clip"
  width_px = 840,
  snap_px = 56,
  refresh_ms = 2000,
  max_file_bytes = 1048576,
  snapshot_max_files = 5000,
  nested_max_depth = 3,
  nested_max_roots = 64,
  trusted_repos = {},      -- e.g. { "~/src/secrets-repo" }
}
```

The Changes panel shows changes one folding section per file, with added and
removed lines and both line numbers. It has two modes, switched with the
**Session** / **All** button in its header:

- **Session** (default): only what the agent sessions in the tab changed. See
  "Session mode" below.
- **All**: every working-copy change in the active pane's directory. It reads
  the directory, not the agent, so it works with any agent and with a plain
  shell.

A tab with no Claude or Codex session whose transcript can be read always
shows All.

There is one panel per **tab**: split panes share it. It is hidden until
switched on, with the **Changes** button on an agent pane's toolbelt, the
sidebar Changes button or the `ToggleDiffPanel` action (also in the command palette as
"Toggle Changes Panel"). There is no default key binding:

```lua
config.keys = {
  { key = "g", mods = "CTRL|SHIFT", action = wezterm.action.ToggleDiffPanel },
}
```

| Key | Default | Meaning |
| --- | --- | --- |
| `enabled` | `true` | Offer the panel at all. `false` removes the toolbelt button and makes `ToggleDiffPanel` do nothing. |
| `position` | `"Right"` | Which side of the terminal area the panel docks to. With the sidebar on the same side, the panel sits inside it. |
| `default_mode` | `"Session"` | The mode a newly opened panel starts in: `"Session"` or `"All"`. |
| `raised_mode` | `"Wrap"` | What a panel shorter than the pane does to the terminal; see below. |
| `width_px` | `840` | Initial width, calibrated for a 2x display like `sidebar_width_px`. A drag overrides it. |
| `avoid_input` | `false` | Keep a raised panel above the active pane's input; see "Keeping clear of the prompt". |
| `long_lines` | `"Wrap"` | A diff line wider than the panel: `"Wrap"` continues it on the next rows (under its own text, without line numbers or marker), `"Scroll"` keeps it on one row and scrolls the diff sideways with a horizontal wheel or Shift + wheel (a bar along the bottom shows where), `"Clip"` cuts it at the edge. |
| `snap_px` | `56` | How close (at 2x) the dragged bottom edge must come to the bottom, or to the docked input strip, to snap onto it. |
| `refresh_ms` | `2000` | How often the visible panel re-reads the directory when nothing tells it to. A tree that is slow to diff is re-read less often than this. A written file does not wait for it: the working copy is watched, and a change is re-read within about a third of a second. Where watching is not possible (a network share, a WSL distro's own filesystem seen from Windows) this poll is the only trigger. |
| `max_file_bytes` | `1048576` | Files larger than this are listed without a diff. |
| `snapshot_max_files` | `5000` | Most files a snapshot baseline may record (see "No version control"). All mode only: Session mode never takes a snapshot. |
| `nested_max_depth` | `3` | How many folder levels below the pane's directory to look for Git and Subversion working copies when the directory itself is in none (see "A folder of working copies"). `0` turns the search off. |
| `nested_max_roots` | `64` | Most working copies that search collects; the panel says when there are more. |
| `trusted_repos` | `{}` | Git repositories (top-level folders, `~` allowed) whose own `.git/config` may run commands while the panel reads them; see "Commands from a repository's own config". |

### Session mode

Session mode starts from the agents, not the directory. For every Claude and
Codex agent in the tab's panes it reads the session transcript for the files
the agent edited (its edit tools, and shell commands that write: `sed -i`, a
`>` redirect, `git mv`, `apply_patch`, …), and diffs only those. An
**OpenCode** agent has no transcript file; its database is read instead: the
files each step's `patch` record lists, its `edit`/`write` calls and its
`apply_patch` texts, including those of its subagents' child sessions. Nothing else
in the tree is read, so the size of the directory does not matter, and the
"More than 5000 files" limit of a snapshot never applies.

Each file is compared with its state **before an agent touched it**:

- A **Claude** session keeps a backup of every file before its first edit
  (`~/.claude/file-history/<session>/`). That backup is the baseline, so only
  the agent's lines show, even in a file that already had uncommitted changes
  of yours, and even in a directory under no version control. When two agents
  edited the same file, the older backup wins.
- Anything without such a backup (Codex, OpenCode, a file changed only
  through the shell, Claude with checkpointing turned off) is diffed against the working
  copy's base by Git or Subversion, narrowed to those files. With no version
  control either, the file is listed with "no earlier copy to compare with".

Left out: a file that is back to its baseline, one an agent created and
removed again, one only *read* in a shell command (`cat`), and files outside
the agent's project (its plan and memory files). The panel says how many of
those it skipped. With more than one agent in the tab, each file names the
agents that touched it.

Session mode follows the agents' transcripts through `refresh_ms`; it does not
watch the tree.

### Size and position

Drag the edge facing the terminal to change the width, the bottom edge to
change the height, or the corner between them for both. The size is remembered
across restarts. While dragging, the terminal keeps its size; it reflows once,
on release.

A bottom edge released within `snap_px` of the bottom snaps to it, and the
panel then runs the full height. With the docked input strip showing
(`rich_input.docked`), the edge also snaps onto the top of the strip.

A panel snapped to the bottom, or resting on the docked input strip, always
takes its columns from the terminal, so the pane's text reflows beside it like
a split; the strip then widens to span the terminal and the panel. Either way
the panel covers the terminal's full height, so it never floats. A *raised*
panel — one that ends part-way down the terminal — follows `raised_mode`:

- `"Wrap"` (default): the text flows around the panel like text around a
  picture in a document. Rows beside the panel end two columns short of it
  and continue on the next row; below the panel, after a one-row gap, rows
  use the full width again. The lines below move down to make room, and the
  oldest lines at the top give way so the prompt and cursor stay in view.
  Only the display wraps: the program keeps its full width, so anything it
  draws across the whole width (a horizontal rule, a right-aligned status)
  is split onto two rows beside the panel. Dragging the panel's edges
  re-flows the text live, and shrinking it gives the freed rows and columns
  back at once. Full-screen programs (anything on the alternate screen —
  agents such as Claude Code run there, as do vim, htop and less) wrap the
  same way: their rows beside the panel are split, and the top rows give
  way. For an editor whose layout must stay intact, snap the panel to the
  bottom (it then takes its columns) or use `"Reserve"`.
  See also `avoid_input` below.
- `"Float"`: the terminal keeps its full width and the panel floats
  over its top corner. An agent's own prompt at the bottom spans the window
  while the panel is raised and narrows when the panel is snapped to the
  bottom; the output behind a raised panel is covered.
- `"Auto"`: by size. A panel up to 40% of the height floats; a taller one
  takes its columns, so the text moves beside it.
- `"Reserve"`: the panel keeps its columns, so nothing is covered.
  The space under it stays empty, except that a docked input strip widens to
  span the terminal and the panel.

### Keeping clear of the prompt

With `avoid_input = true`, a raised panel (any `raised_mode`) never reaches
down to the active pane's input. The input starts at the nearest horizontal
rule above the cursor — the `────` line that opens Claude Code's input box —
or, with no rule within 24 rows (a shell prompt), at the cursor's row. The
panel's bottom edge stays one row above it: as a prompt grows by a line the
panel rises by a row, and as it shrinks the panel goes back down to the
height it was dragged to, which is what is remembered. A panel snapped to the
bottom or resting on the docked strip is not moved; neither is one over a
pane other than the active one. Off by default: the panel then stays exactly
where it was dragged.

Under the header, one line sums up the set: how many files, and how many of
them were modified, added, deleted, renamed or left in conflict.

Below it is the file index: one chip per changed file, wrapping onto up to
three rows, each with the file's status, name and line counts. Clicking a chip
scrolls to that file's diff. When more files changed than fit, a `+N more`
marker ends the strip: click it to show every file's chip, and `less` to fold
the index back. The index is hidden when
only one file changed.

Files are ordered by when they were last written, newest first, so a file an
agent has just touched rises to the top of both the index and the list. A file
written in the last 20 seconds carries a dot. If you have scrolled down, your
place is kept when the order changes.

### Where the changes come from

| Directory | Source | Compared with |
| --- | --- | --- |
| Inside a Git repository | `git diff HEAD` plus untracked files | The last commit |
| Inside a Subversion working copy | `svn status` and `svn diff` | The pristine BASE |
| Above Git or Subversion working copies | Each working copy as above, shown together | Each one's own base |
| None of these | A snapshot taken by the panel | The directory as it was when the panel first opened there |

Git and Subversion are read with their command-line clients, which must be
installed. Nothing is written to the repository, and Git is run with
`--no-optional-locks` so it never contends with an agent for the index.

A symbolic link is shown with its target's text only when that target is a
file inside the working copy. A link that leads out of it (a planted
`notes.txt -> ~/.ssh/id_ed25519`, say) is listed with "link to …, outside
this folder" instead.

#### Commands from a repository's own config

The panel runs Git by itself, in any folder a pane visits: a downloaded
archive, or a nested checkout found under it that you never opened. A
repository's own `.git/config` (and `config.worktree`, and the files they
include) can name commands Git then runs: an fsmonitor hook,
`diff.<driver>.textconv` and `filter.<driver>.clean`/`smudge`/`process`.
Unless the repository is in `trusted_repos`, the panel switches off those it
finds there for its own Git calls:

- an fsmonitor hook is turned off (Git's built-in `core.fsmonitor = true`
  daemon is kept);
- a repository-defined `textconv` driver means `--no-textconv`, so its files
  diff as plain text;
- a repository-defined filter becomes no filter, so the diff compares the
  stored content as it is.

Submodules are compared by commit only (`--ignore-submodules=dirty`): telling
whether one is dirty would run Git under the submodule's own config.

Your global and system Git config is not touched: a global Git LFS setup, or
your own `textconv` drivers, keep working. A repository whose tools put
commands in its local config, such as git-crypt or `git lfs install --local`,
shows them again once trusted:

```lua
config.diff_panel = {
  trusted_repos = { "~/src/vault", "/work/assets" },
}
```

### A folder of working copies

A workspace often has no checkout of its own, only one per module:
`workspaceTrunk/ServiceLayerFile/.svn`, `workspaceTrunk/CDP4JClient/.svn`, …
When the pane's directory is in no working copy, the panel looks up to
`nested_max_depth` folder levels below it for Git and Subversion working
copies, and shows all their changes in one list. That needs at least two
working copies, or a folder with no files of its own: a project that merely
holds one checkout (a vendored clone, say) keeps the snapshot of its own
files, and the home directory is never searched. Each path is prefixed with
its module's folder, and the header reads e.g. `SVN ×12`. A working copy's
own subfolders are not searched further, and hidden folders, `node_modules`,
`target` and the like are skipped. The search stops after `nested_max_roots`
working copies or 2000 folders, and its answer is reused for 30 seconds, so a
module checked out meanwhile shows up within that time. A module whose client
fails is named in the note under the header; the others are still shown.

### Only this session's files

The panel shows the whole working copy against its base, including other and
older changes. When the pane runs a Claude Code or Codex session that the
sidebar's agent section has matched to it, the header offers **Session**: it
narrows the list to the files that session touched, as its transcript records
them, and **All** goes back. The note under the header says how many of the
changed files are left.

A file counts as touched when an edit tool wrote it (`Edit`, `Write`,
`MultiEdit`, `NotebookEdit`, Codex `apply_patch`), when a command that
certainly changes it named it (`svn mv`/`rm`/`add`/…, `git mv`/`rm`, `mv`,
`cp`, `rm`, `sed -i`, `patch <file>`, a `>` redirect), and also when its path
merely appears in a shell command — a Python script rewriting a file in binary
mode to keep its line endings, say. That last kind may have been a read, so
such a file carries the note "named in a shell command by this session".
Relative paths are resolved against the directory each command ran in,
following a leading `cd`. A transcript is read incrementally; of one longer
than 64 MiB only the last 64 MiB count.

### No version control

With neither Git nor Subversion there is no "before" to compare with, so the
first time the panel opens in such a directory it records one, and shows what
changes from then on. **Reset** in the panel header makes the present the new
baseline.

The baseline honours `.gitignore` and `.ignore` files and skips
`node_modules`, `target`, `.venv` and similar. It holds a copy of each text
file up to `max_file_bytes`, kept under `diff-snapshots` in the data directory,
readable by you alone. Baselines unused for 30 days are removed. A directory
with more than `snapshot_max_files` files is refused with "More than 5000
files here; open the panel in a project folder" (the number is the setting).

### Limits

- Panes on an SSH or multiplexer domain show "not available for remote panes
  yet": the files are not on this machine.
- Long lines are cut at the panel's edge; there is no horizontal scrolling.
- At most 4000 diff lines are shown per file.

## SSH Quick-Launch (mosh / Eternal Terminal)

TGZTerminal adds an SSH button to the sidebar's launch row (right of the agent launcher)
for pre-registered SSH connections. Each connection opens in a new tab.

- **Left-click** connects to the default host, and the button names it
  (`SSH · prod`, or just `prod` where that does not fit). The default is `sidebar_ssh_default_host` when set, else
  the host used most recently. With neither, the button reads `SSH Connect`
  and a left-click opens the host menu.
- **Right-click** (or Ctrl+click on macOS) always opens the host menu. Its
  first row is a search field that stays in place while the hosts scroll:
  type to narrow the list, Enter connects to the first match, Esc closes.
- The button is always in the footer, unless you take it out with
  "Customize buttons". With no host yet, a click opens **New SSH
  connection**; with hosts, the menu's last row, `+ New connection…`, does.

### New SSH connection

A form for one host: a name (what the menu and `ssh <name>` call it), the
host, a user and a port (both optional), how you sign in (password, or a key
file) and what connects (SSH, Mosh or ET). Tab or the arrows move between
fields, Left/Right change a choice, Ctrl+V (Cmd+V on macOS) pastes, Enter saves
and connects in a new tab, Esc closes.

Save adds a `Host` block to `~/.ssh/config` (`%USERPROFILE%\.ssh\config` on
Windows), so `ssh`, `mosh` and `et` all know the host by its name and the
host shows up in this menu like any other. The block goes in front of the
first `Host`, `Match` or `Include` line (and the comments right above it),
since ssh takes each setting from the first block that matches: at the end,
a `Host *` or an included file would override it. Nothing else in the file
changes. A name that is already a `Host` there is refused rather than
shadowed, and so is a host whose user, port or address would lose to a line
above every block (such a line applies to all hosts). A name cannot start
with `-`. A key is written as `IdentityFile` with `IdentitiesOnly yes`; a
Windows key path is written with `/` separators, which every Windows ssh
reads, and a `%` in it is doubled. **Passwords are never
saved:** OpenSSH has no setting for one, so ssh asks for it in the terminal
when it connects. Which program connects is remembered per host name in the
UI state file (names only). Mosh and ET must be installed; the form says so
when they are not.

These hosts connect with the real `ssh`, `mosh` or `et` command rather than
WezTerm's built-in SSH, so ssh's own prompts, agent and known-hosts apply.
While `config.ssh_domains` is set in Lua the menu lists those domains only,
as before, and hosts added here are reached with `ssh <name>`.

```lua
-- An ssh_domains name or a ~/.ssh/config alias, in any case.
config.sidebar_ssh_default_host = "prod"
```

| Key | Type | Default | Meaning |
|---|---|---|---|
| `sidebar_ssh_default_host` | string | unset | Host a left-click on the SSH button connects to. A name that matches no host falls back to the most recently used one. |

The list comes from `config.ssh_domains` — the same key upstream WezTerm
uses — plus two new per-domain fields:

| Key (on `SshDomain`) | Type | Default | Meaning |
|---|---|---|---|
| `transport` | enum | `"WezTerm"` | `"WezTerm"` (wezterm's own SSH; whether it also runs the mux on the remote is the domain's `multiplexing`), `"Ssh"` (same connection path, shown with an `ssh` badge), `"Mosh"` (requires `mosh` on `PATH`), `"Et"` (requires `et` on `PATH`), or `"Custom"` (run an arbitrary argv you supply — see `custom_command`). |
| `extra_args` | list of string | unset | Appended to the spawn argv for `Mosh`/`Et`/`Custom` only. Ignored for `WezTerm`/`Ssh` (use `ssh_option` for those). |
| `custom_command` | list of string | unset | Literal argv run when `transport = "Custom"`. Use a wrapper script, an autossh invocation, a Secretive-mediated `ssh user@secretive_alias`, or anything the built-in transports cannot name. First element is probed on `PATH`; missing binary hides the row. |

```lua
config.ssh_domains = {
  {
    name = "prod",
    remote_address = "prod.example.com",
    username = "tim",
    transport = "Mosh",        -- mosh user@prod.example.com
    extra_args = { "--predict=adaptive" },
  },
  {
    name = "jumpy",
    remote_address = "jumpy.example.com:2022",
    username = "tim",
    transport = "Et",           -- et tim@jumpy.example.com:2022
  },
  -- Secretive (macOS): a regular `ssh` invocation whose Host alias is
  -- resolved by ~/.ssh/config to the actual host, while the key is served
  -- by the Secretive ssh-agent (SSH_AUTH_SOCK). A plain `Ssh`/`WezTerm`
  -- transport already works with Secretive because wezterm-ssh forwards
  -- the agent — use `Custom` only when you want a wrapper command, e.g.
  -- autossh or a host alias that bypasses ~/.ssh/config.
  {
    name = "secretive-ansible",
    remote_address = "ignored",  -- required by SshDomain schema, unused by Custom
    transport = "Custom",
    custom_command = {
      "ssh",                     -- probed on PATH first
      "ansible_direct@ansible_secretive",
    },
  },
}
```

Discovery and behavior:

- `WezTerm`/`Ssh` rows spawn through `SpawnTabDomain::DomainName("<name>")`
  and reuse the wezterm-native SSH path (auth, ssh_config, optional mux).
  An SSH agent — including macOS Secretive, which exposes keys via
  `SSH_AUTH_SOCK` — is forwarded automatically because
  `mux_enable_ssh_agent` defaults to `true`. No `Custom` config needed for
  plain Secretive: just declare the host with `transport = "Ssh"` (or put
  an `Host ansible_secretive` block in `~/.ssh/config` and let the
  auto-generated domain pick it up).
- `Mosh` rows spawn `mosh <user@host>` as a plain shell command in the
  **local** domain — mosh owns its own reconnect and bypasses the wezterm
  mux entirely. A port in `remote_address` (`host:2222`) is handed to the
  ssh that mosh bootstraps through: `mosh --ssh="ssh -p 2222" <user@host>`.
  The row is hidden when `mosh` is not on `PATH`.
- `Et` rows similarly spawn `et <user@host[:port]>`. Hidden when `et` is
  not on `PATH`.
- `Custom` rows run `custom_command` verbatim (plus `extra_args`) as a
  plain shell command in the local domain. Use this for autossh
  (`custom_command = { "autossh", "-M", "0", "user@host" }`), a wrapper
  script, or any program that brandishes its own connection lifecycle. An
  empty `custom_command` or a non-executable first element silently hides
  the row, matching the mosh/et behavior.
- Auto-generated entries from `wezterm.default_ssh_domains()` always use
  `transport = "WezTerm"`, matching previous behavior; only your own
  `ssh_domains` entries opt into mosh/et/custom.
- **One row per `~/.ssh/config` host.** With no `ssh_domains` in your Lua
  config, every `Host` in the ssh config is registered twice by upstream, as
  `SSH:<host>` (plain) and `SSHMUX:<host>` (remote mux). The dropdown lists
  the plain one only; the mux variant stays available from the new-tab
  dropdown's domain list. Domains you declare yourself are listed exactly as
  declared, with an `ssh` or `mux` badge according to their `multiplexing`.
- Rows from the ssh config also show where the alias points when that adds
  something: `web  · ssh · deploy@10.0.0.5:2222 via bastion`. The default
  port, your own username and a hostname equal to the alias are left out.
- The ssh config files (including every `Include`) are read on a background
  thread and re-read every 60 seconds, so a host you add shows up within a
  minute without a config reload.
- Binary lookup uses `PATH` and then `fallback_command_dirs`
  (`~/.local/bin`, `~/bin`, `/opt/homebrew/bin`, …) for the same
  Finder/Dock launchd-PATH reason as the agent launcher. The resolved
  absolute path is what gets spawned.
- Reconnect, roaming, and UDP/TCP behavior for mosh/et are owned by
  those transports — TGZTerminal only pre-registers and launches them.

The dropdown is hidden entirely when no row is usable (no `ssh_domains`
and no sidecar binaries installed).

### Filtering, recents and the keyboard

- **Type to search.** The dropdown's first row is a search field. While the
  dropdown is open, typing narrows it to the
  rows containing every word you typed (in the host, its details or its
  badge, case-insensitively). `Backspace` edits, `Enter` connects to the
  first match, `Esc` closes. A list longer than 14 rows scrolls.
- **Recent hosts first.** The last 8 hosts you connected to from the dropdown
  lead the list, above a divider. Their domain names (nothing else) are kept
  in the UI state file, `tgz-ui-state.json` in the data directory.
- **`ShowSshHostMenu`** opens the dropdown from the keyboard. When the
  sidebar button is not on screen it opens the launcher's fuzzy domain list
  instead. It is in the command palette and has no default key:

```lua
config.keys = {
  { key = 'h', mods = 'SUPER|SHIFT', action = wezterm.action.ShowSshHostMenu },
}
```

## Pane Layouts

A tab's panes can be rearranged as a preset, and layouts of your own open a
new tab with a command per pane. The **Layouts** button of the footer (or
`Cmd+Opt+L`, `ShowPaneLayoutMenu`) lists:

- **Balance panes** (`BalancePanes`, `Cmd+Opt+=`): every split gets an equal
  share of its space, the way tmux's even layouts divide it.
- the presets (`ApplyPaneLayout '<name>'`):

  | Preset | Arrangement | Fewest panes |
  |--------|-------------|--------------|
  | `EvenColumns` | side by side, equal widths | 2 |
  | `EvenRows` | stacked, equal heights | 2 |
  | `MainLeft` | the active pane on the left half, the rest stacked beside it | 2 |
  | `MainTop` | the active pane across the top 60%, the rest side by side below | 2 |
  | `Grid` | as square as the count allows, filled column by column | 4 |
  | `AgentPlusShell` | the active pane on the left 60%, the rest stacked beside it | 3 |

  A preset arranges the panes the tab already has, in their order, and never
  closes one. A tab with fewer than the preset's fewest gets shells, in the
  active pane's directory and domain. A window too small to give every pane
  a cell says so and changes nothing.
- your own layouts, from `tgz_layouts`.

**Your own layouts.** Each opens a new tab:

```lua
config.tgz_layouts = {
  {
    name = 'Review',
    layout = 'AgentPlusShell',
    cwd = 'ProjectRoot',
    panes = {
      { args = { 'claude' } },
      { args = { 'lazygit' } },
      {},
    },
  },
}
```

| Field | Meaning |
|-------|---------|
| `name` | What the menus call it; `OpenPaneLayout '<name>'` opens it. |
| `layout` | A preset from the table above; `MainLeft` when unset. The first pane takes the main slot. |
| `panes` | The panes in order, each a `SpawnCommand` (`args`, `cwd`, `domain`, `set_environment_variables`, `label`). `{}` is the default shell. |
| `cwd` | Where panes without a `cwd` of their own start: `ActivePane` (default) or `ProjectRoot`, which walks up by `agent_ui.launcher.project_markers` like the agent launcher. |

They are listed in the Layouts menu, in the right-click `+ New Tab` menu (with a
**Pane layouts…** row into the presets), and in the command palette.

**Keys.** `tgz_pane_keys` (default `true`) adds the pane keys of iTerm2 and
cmux to upstream's:

| Key | Action |
|-----|--------|
| `Cmd+D` / `Cmd+Shift+D` | split right / down |
| `Cmd+Opt+Arrows` | move focus |
| `Cmd+Ctrl+Arrows` | resize by 5 cells |
| `Cmd+Shift+Return` | zoom the pane |
| `Cmd+Opt+=` | balance panes |
| `Cmd+Opt+L` | the Layouts menu |
| `Cmd+Opt+1` … `Cmd+Opt+6` | Columns, Rows, Main left, Main top, Grid, Agent + shells |

Like every default key they give way to a binding of your own on the same
keys; `false` leaves upstream's keys exactly as they are. The Layouts menu
shows the key bound to each row (a `tgz_layouts` entry shows one once you bind
`OpenPaneLayout`), and Settings → Input has a switch for `tgz_pane_keys`. `Cmd+D` also brings
`Ctrl+Shift+D`, as upstream's `Cmd` keys bring their `Ctrl+Shift` twins.

**Command line.** The same from scripts, against the pane in `WEZTERM_PANE`
or `--pane-id`:

```sh
tgzterminal cli apply-layout main-left      # Lua or kebab names; the pane takes the main slot
tgzterminal cli apply-layout grid --no-fill # only the panes there are
tgzterminal cli balance-panes
```

A mux server older than this release answers these with an error; nothing
else about the protocol changed.

## Update Checking

These are upstream WezTerm keys whose fork behavior differs; they are documented
in full in `docs/config/lua/config/check_for_updates.md`.

| Key | Default | Meaning |
|---|---|---|
| `check_for_updates` | `true` | Periodically ask GitHub whether a newer release of this fork exists. Upstream WezTerm also defaults this to true; earlier TGZTerminal builds defaulted it to `false`. |
| `check_for_updates_interval_seconds` | `86400` | Seconds between checks. |
| `show_update_window` | `false` | Deprecated no-op, kept for config compatibility. |

When a newer release is found, the notification's click target is the release
artifact for the running platform — `TGZTerminal.dmg`, `TGZTerminal-Setup.exe`,
or the portable `TGZTerminal-windows-portable-<tag>.zip` — falling back to the
release page when the release publishes nothing for this platform. The mux
banner always links the release page. Nothing is downloaded or installed
without the user acting on the notification.

The `CheckForUpdates` key assignment runs the same check on demand and always
reports a result, including "up to date". It is registered in the command
palette and the Help menu.

```lua
config.keys = {
  { key = 'U', mods = 'CTRL|SHIFT', action = wezterm.action.CheckForUpdates },
}
```

Asset names are derived from `BRAND_PRODUCT_NAME` (see below), so a rebranded
overlay fork resolves its own artifacts without patching the updater.

## Branding (build-time)

These are compile/package-time environment variables, not Lua config keys. Each
defaults to the standard TGZTerminal value, so a build with none of them set is
identical to the default TGZTerminal build. They exist so an overlay fork can
rebrand without patching source.

`ci/build-macos-bundle.sh` reads:

| Env var | Default | Controls |
|---|---|---|
| `BRAND_APP_NAME` | `TGZTerminal` | `.app` and `.dmg` names, `CFBundleName`, `CFBundleDisplayName`, DMG volume name |
| `BRAND_BUNDLE_ID` | `com.tgzterminal.app` | `CFBundleIdentifier` |
| `BRAND_CLI_BIN` | `tgzterminal` | CLI binary name in `Contents/MacOS` (the `wezterm` compatibility symlink is always kept) |
| `BRAND_ICON` | _(unset)_ | Path to a `.icns` copied over `Contents/Resources/terminal.icns`; the build fails if set but missing. `CFBundleIconFile` stays `terminal.icns`. |

`config` and `wezterm-gui-subcommands` read two more at compile time (each crate
emits `cargo:rerun-if-env-changed`, so a flavour switch forces a rebuild):

| Env var | Default | Controls |
|---|---|---|
| `BRAND_FLAVOR` | `tgz` | Build flavour name (`config/src/brand.rs`). Anything other than `tgz` suffixes the two state files (`tgz-ui-state-<flavor>.json`, `tgz-last-session-<flavor>.json`) so two flavours running side by side do not overwrite each other's UI state. |
| `BRAND_ACCENT` | _(unset)_ | Brand accent as `#RRGGBB`: what the chrome means by *active / focused*, and the cool end of the agent ring. **Setting it is what makes a build "branded"**: `sidebar_theme` and `agent_ui.ring_colors` then default to `"Brand"`. Defaults only — Lua still wins. |
| `BRAND_ATTENTION` | _(unset)_ | Brand attention colour as `#RRGGBB`: the waiting-queue dot, its pip, the selection bar, the attention line, the ring's warm end and the waiting glow. Falls back to the stock amber. |
| `BRAND_NEUTRAL` | _(unset)_ | Brand neutral as `#RRGGBB`: the grey the dark chrome is tinted with, and the exact colour of meta text. Falls back to a near-grey. |
| `BRAND_WINDOW_CLASS` | `org.wezfurlong.wezterm` | Default window class (`wezterm-gui-subcommands`). Single-instance detection resolves the gui socket from the window class, **not** the bundle id, so a branded build must set this or it will adopt a running stock instance's windows instead of opening its own. Equivalent to passing `--class` on every launch. |

`wezterm-gui` reads these at compile time (via `option_env!`, resolved in
`wezterm-gui/src/brand.rs`):

| Env var | Default | Controls |
|---|---|---|
| `BRAND_GITHUB_REPO` | `timjensgrossinger/tgzterminal` | `owner/repo` used for update/release queries |
| `BRAND_PRODUCT_NAME` | `TGZTerminal` | Product name in the update User-Agent and update notifications, and the prefix used to match release assets (`<name>.dmg`, `<name>-Setup*.exe`, `<name>-windows-portable-*.zip`) |

`CFBundleExecutable` stays `wezterm-gui`, and the internal namespaces
(`tgzterminal.worktree` user var, `TGZTERMINAL_BIN`, `.cache/tgzterminal`) are
unaffected by branding.

### Build flavours

A flavour is a rebranded build of the same binary: same features, different
identity, different *default* chrome colours. Nothing in this repo names a
specific brand — a downstream fork supplies its identity entirely through the
environment, so its diff stays out of the `.rs` files and merging this repo's
changes never conflicts on them:

```sh
BRAND_APP_NAME=acme BRAND_BUNDLE_ID=com.acme.terminal BRAND_CLI_BIN=acme \
BRAND_PRODUCT_NAME=acme BRAND_FLAVOR=acme BRAND_WINDOW_CLASS=com.acme.terminal \
BRAND_ACCENT='#00AAA7' BRAND_ATTENTION='#ED6B06' BRAND_NEUTRAL='#63656A' \
BRAND_ICON=assets/branding/acme/acme.icns \
CARGO_TARGET_DIR=target-acme \
  ci/build-macos-bundle.sh --native
```

Notes:

- A separate `CARGO_TARGET_DIR` is worth setting: the brand is a compile-time
  input, so sharing `target/` makes the two flavours rebuild each other.
- `BRAND_WINDOW_CLASS` is not optional for a side-by-side install. Single-instance
  detection resolves the gui socket from the window class, not the bundle id.
- Brand colours are parsed at compile time by a `const fn`, so a malformed hex is
  a build error rather than a silent fallback.
- For the icon, `ci/make-icns.sh <square-image> <out.icns>` converts a ≥1024px
  square PNG. `BRAND_ICON` hard-fails when set but missing, so only set it once
  the file exists.

## Portable mode (Windows)

On Windows only, configuration precedence depends on a file rather than a config
key. When a file named `.portable` sits next to the executables, these three
locations take precedence over their counterparts in your user profile:

| In the program folder | Instead of |
|---|---|
| `wezterm.lua` | `%USERPROFILE%\.wezterm.lua`, `%USERPROFILE%\.config\wezterm\wezterm.lua` |
| `colors\` | the `colors` directory of each config dir |
| `wezterm_modules\` | later entries on the Lua `package.path` |

The portable `.zip` ships that marker; the installer never does, and actively
deletes one it finds. So an extracted zip behaves like a self-contained tool on a
thumb drive, while an installed build reads only your own configuration — which
matters because the program folder belongs to the installer, and a file dropped
there would otherwise outrank every user's config on the machine.

- `TGZTERMINAL_PORTABLE=1` forces portable mode on, `=0` forces it off, for a
  layout the marker does not describe.
- `--config-file` and `WEZTERM_CONFIG_FILE` outrank all of the above in both
  modes.
- A `wezterm.lua` found next to the executable without a marker is ignored, and
  logs a warning once saying so.

Nothing is portable about *state*: UI state, caches and sockets always live under
the user profile (`%APPDATA%\wezterm`, `%LOCALAPPDATA%\wezterm`,
`%USERPROFILE%\.local\share\wezterm`), in either mode.

## What is not configurable

Some sidebar and toolbelt chrome has no config key at all. It is listed here so
you are not left hunting for one.

| Chrome | What governs it |
|---|---|
| Search box | Appears when the sidebar is wider than 96px. The `Search tabs...` placeholder is hardcoded, and steps down to `Search...` / `Search` when the row is narrow. |
| Auto-hide toggle button | Always drawn alongside the search row. Clicking it persists a value that then overrides `sidebar_auto_hide`. |
| Worktree toggle | Always the first toggle of the footer's view strip, as a folder icon; lit while the panel is open. |
| `+ New Tab` button and label | Always drawn. `new_tab_menu.enabled` controls only its right-click picker, not the button. |
| Collapsed icon-rail composition | Derived from the auto-hide state and whether an agent CLI was discovered. Two-character badges come from an adapter's `short_label`. |
| Toolbelt button labels, sizes and drop order | Hardcoded. When the strip is too narrow buttons are dropped in a fixed order (Input/Compose, then Details, Attach, Resume), and Stop is the last one standing. |
| Per-toolbelt-button visibility | Toolbelt visibility is derived. Herd-row `Stop` is governed by `agent_ui.show_stop`; it appears when the agent can be interrupted. `Attach` / `Resume` / `Details` need their action templates *and* the control-action gate; `Input` / `Compose` follow `rich_input.enabled` and `rich_input.docked`. If a button is missing, it is a detection or a gate question — see *How an agent is identified*. |
| Tab-row Copy icon size and threshold | Hardcoded. It matches the close button's size but is centred in its own slot. It stays at every width its box fits, shrinking its slot at the 140px drag floor; the title is shortened instead. |
| Sidebar spacing, radii and row geometry | Compile-time constants. |
| Secret mask character, `[REDACTED]` text and the built-in rule list | Hardcoded. `secret_masking.builtin_patterns = false` drops the built-in rules as a whole; individual ones cannot be switched off. |
| Individual sidebar colors | No per-element keys. The whole palette is derived — see `sidebar_theme` for which source it derives from. The attention colour (waiting-queue dot, pip, selection bar, attention line) comes from the palette too, so it follows the theme rather than being separately settable. |
| Worktree picker behavior | `config.file_browser` — `shell` picks where the picker runs (`"Auto"` / `"Wsl"` / `"GitBash"`), `wsl_distro` names the distro when the target pane is not a WSL pane, `editor_command` opens selections, and `split_size_percent` sizes the split. The picker's internal script, its cache location and the fzf fallback prompt are not configurable. |
| Worktree panel behavior | `ui`, `width_px`, `show_hidden`, `respect_gitignore`, `editor_command`, `editor_placement` and `reuse_editor_pane`, plus the `file-tree-open-file` event. The panel docks on the left, the editor split goes to the right of the shell pane at 50%, the panel re-reads every 2 seconds, the filter searches at most 200,000 files and shows 500 matches, the preview reads 2,000 lines / 128 KB, and the panel's keys and menu are fixed; none of these are configurable. |

`file_browser.list_command` is deprecated and does nothing.


## Notifications

Every system notification TGZTerminal shows, with one master switch. All of
these are in the Settings tab under **Notifications**.

```lua
config.tgz_notifications = {
  enabled = true, -- master switch: off silences every notification and clears the dock badge
  copy = true,    -- "Copied ..." confirmations
  status = true,  -- feedback and errors from agent, layout, Worktree and sidebar actions
}
```

| Kind | Key |
|---|---|
| Everything | `tgz_notifications.enabled` (also covers program alerts, update notices and upstream error toasts) |
| An agent is waiting for you | `agent_ui.waiting_notification` |
| Programs' own alerts (OSC 9 / OSC 777) | `notification_handling` (upstream: `AlwaysShow`, `NeverShow`, `SuppressFromFocusedPane`, `SuppressFromFocusedTab`, `SuppressFromFocusedWindow`) |
| Update available | `check_for_updates` |
| Copy confirmations | `tgz_notifications.copy` |
| Status and errors | `tgz_notifications.status` |
| Dock badge (macOS) | `agent_ui.dock_badge` |

## Assist (experimental): Ask panel, command blocks, terminal tools for agents

Experimental and off by default. Every switch is in the Settings tab under
**Assist (experimental)**.

```lua
config.assist = {
  -- Inject OSC 133 shell integration into new zsh tabs (the local domain's
  -- default program only). Your own .zshenv/.zprofile/.zshrc/.zlogin still run.
  shell_integration = false,
  -- Failed-command marks (a red bar beside the command and its output),
  -- Cmd+Up/Down between prompts, Cmd+Shift+C copies the last output.
  command_blocks = false,
  ask = {
    enabled = false,          -- Cmd+I opens the Ask panel on a shell pane
    provider = 'claude',      -- 'claude', 'codex', or a key of assist.providers
    model = nil,              -- passed to the provider when set
    effort = 'low',           -- ordinary question
    think_effort = 'high',    -- Alt+Enter: think longer
    context_blocks = 3,       -- recent commands sent with a question
    max_context_bytes = 24000,
    timeout_secs = 120,
    tools = 'ReadOnly',       -- 'ReadOnly' (Read/Grep/Glob in the pane's folder) or 'ContextOnly'
    deny_read = { '**/.env*', '~/.ssh/**', '~/.aws/**', '~/.gnupg/**',
                  '**/*.pem', '**/*.key', '**/id_rsa*', '**/id_ed25519*' },
  },
  -- Your own providers; the prompt is written to stdin.
  providers = {
    -- gemini = { argv = { 'gemini', '-p' }, stream = 'Text' },
  },
  risk_labels = true,         -- Only looks / Changes things / Deletes; a delete asks before it runs
  mcp = {
    enabled = false,          -- answer `wezterm cli get-blocks` / `wezterm cli mcp`
    allow_insert = false,     -- offer agents a tool that pastes a command (never presses Enter)
  },
}
```

**Command blocks** need OSC 133 marks. With `shell_integration` on, a new zsh
tab starts with `ZDOTDIR` pointing at `<data dir>/shell-integration/zsh`,
whose `.zshenv` puts your `ZDOTDIR` back, sources your own `.zshenv` and
loads `wezterm.sh` at the first prompt. bash, fish and PowerShell are not
injected; source `wezterm.sh` yourself, or the prompt is guessed from its
shape (no exit codes then). Exit codes are only known for local panes.

**Ask** (Cmd+I, or *Ask about this pane* in the palette) opens a card over the
bottom of the pane. Enter on an empty field explains the last failed command;
typing asks anything. The card shows what is sent ("Sees: ..."): the last
commands with output and exit codes, the folder, the selection (or the screen
text in a full-screen program) and the two previous turns, all passed through
`secret_masking` first. The answer streams in, followed by the commands it
suggests. ↑/↓ picks one, Enter pastes it at the prompt, Cmd+Enter runs it, and
a command labelled *Deletes* asks once more. Esc stops a running request,
then closes the card. Agent panes are left alone: ask the agent.

The `claude` provider runs `claude -p` on your own Claude login with
`--safe-mode` (your hooks, plugins, MCP servers and CLAUDE.md stay out),
`--no-session-persistence`, `--tools Read,Grep,Glob` (none for a remote pane
or `ContextOnly`), `--permission-prompts none` and a deny rule for every
`deny_read` pattern. `codex` runs `codex exec --sandbox read-only`. The risk
label is a local reading of the command text, not a sandbox: it never calls
an unknown command "Only looks", but obfuscated commands can fool it.

**Terminal tools for agents.** With `mcp.enabled`, `wezterm cli get-blocks
[--pane-id N] [--last K] [--failed-only] [--format json]` prints a pane's
recent commands, and `wezterm cli mcp` serves the same as a stdio MCP server
with `terminal_list_panes` and `terminal_last_blocks` (plus
`terminal_insert_command` with `allow_insert`). Output is masked with
`secret_masking` and capped at 16 KB per command. *Connect terminal tools to
Claude Code* in the palette registers it user-wide via `claude mcp add
--scope user tgzterminal -- <app>/wezterm cli mcp`; for another CLI, add that
command line as a stdio MCP server yourself (it needs `WEZTERM_PANE` and
`WEZTERM_UNIX_SOCKET` from the pane's environment).
