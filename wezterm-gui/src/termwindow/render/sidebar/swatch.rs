//! The colour grid for a tab (background, text) or a tab group, opened from
//! their right-click menus. The grid itself is the Settings tab's colour
//! picker (`paint_swatch_grid` is shared), so both pick from the same 48
//! swatches.
//!
//! While the grid is open the row it colours shows the swatch under the
//! mouse (or the keyboard's) as a preview; Esc closes it with nothing
//! changed.

use super::{lerp_rgba, opaque};
use crate::quad::TripleLayerQuadAllocator;
use crate::termwindow::tgz_settings::catalog::{color_swatches, SWATCH_COLUMNS};
use crate::termwindow::tgz_tab_colors::{self, RowColors, TabColors};
use crate::termwindow::tgz_tab_groups::GroupId;
use crate::termwindow::{SwatchPopup, SwatchTarget, TermWindow, UIItem, UIItemType};
use ::termwiz::input::KeyCode;
use ::window::color::LinearRgba;
use ::window::{Modifiers, RectF, WindowOps};
use mux::tab::TabId;
use mux::Mux;

/// Cell edge of the sidebar's grid, logical px.
const CELL: f32 = 24.;
const PAD: f32 = 8.;

impl TermWindow {
    /// Paints a grid of colour cells into `rect` (its border and ground
    /// included). `item` names each cell's hit item; `lit` says which cell
    /// wears the accent ring. Shared by the Settings tab's picker and the
    /// sidebar's.
    pub(crate) fn paint_swatch_grid(
        &mut self,
        layers: &mut TripleLayerQuadAllocator,
        rect: RectF,
        pad: f32,
        cell: f32,
        swatches: &[String],
        ground: LinearRgba,
        border: LinearRgba,
        accent: LinearRgba,
        lit: impl Fn(usize, &UIItemType) -> bool,
        item: impl Fn(usize) -> UIItemType,
    ) -> anyhow::Result<()> {
        let dpi_scale = (self.dimensions.dpi as f32 / 96.).clamp(1., 2.5);
        let stroke = dpi_scale.round().max(1.);
        self.sidebar_rounded_fill(layers, 0, rect, 8. * dpi_scale, border)?;
        self.sidebar_rounded_fill(
            layers,
            0,
            euclid::rect(
                rect.origin.x + stroke,
                rect.origin.y + stroke,
                rect.size.width - stroke * 2.,
                rect.size.height - stroke * 2.,
            ),
            (8. * dpi_scale - stroke).max(0.),
            ground,
        )?;
        let inset = (2. * dpi_scale).round().max(1.);
        for (at, hex) in swatches.iter().enumerate() {
            let Some(color) = tgz_tab_colors::parse_hex(hex) else {
                continue;
            };
            let x = rect.origin.x + pad + (at % SWATCH_COLUMNS) as f32 * cell;
            let y = rect.origin.y + pad + (at / SWATCH_COLUMNS) as f32 * cell;
            let item_type = item(at);
            let is_lit = lit(at, &item_type);
            if is_lit {
                // A ring in the accent, then the colour inside it.
                self.sidebar_rounded_fill(
                    layers,
                    0,
                    euclid::rect(x, y, cell, cell),
                    5. * dpi_scale,
                    accent,
                )?;
            }
            let pad = if is_lit { inset * 2. } else { inset };
            self.sidebar_rounded_fill(
                layers,
                0,
                euclid::rect(x + pad, y + pad, cell - pad * 2., cell - pad * 2.),
                (4. * dpi_scale).min((cell - pad * 2.) * 0.5),
                color,
            )?;
            self.ui_items.push(UIItem {
                x: x as usize,
                y: y as usize,
                width: cell as usize,
                height: cell as usize,
                item_type,
            });
        }
        Ok(())
    }

    /// Opens the grid for `target` where its menu was, the target's current
    /// colour highlighted.
    pub(crate) fn open_sidebar_swatch(&mut self, x: usize, y: usize, target: SwatchTarget) {
        let current = self.swatch_current(&target);
        let highlighted = current.and_then(|hex| {
            color_swatches()
                .iter()
                .position(|swatch| swatch.eq_ignore_ascii_case(&hex))
        });
        self.sidebar_context_menu = None;
        self.sidebar_swatch = Some(SwatchPopup {
            x,
            y,
            target,
            highlighted,
            keyboard: false,
        });
    }

    /// `ShowTabColorPicker`: the grid for the active tab, opened under its
    /// sidebar row, or mid-window when the row is not on screen. Starts with
    /// the keyboard on the grid.
    pub(crate) fn show_tab_color_picker(&mut self) {
        let Some(tab) = self.active_tab_id() else {
            return;
        };
        let row = self
            .ui_items
            .iter()
            .find(|item| matches!(item.item_type, UIItemType::SidebarTab { active: true, .. }))
            .map(|item| (item.x + item.width / 2, item.y + item.height));
        let (x, y) = row.unwrap_or((
            self.dimensions.pixel_width / 3,
            self.dimensions.pixel_height / 4,
        ));
        self.open_sidebar_swatch(x, y, SwatchTarget::TabBg(tab));
        if let Some(popup) = self.sidebar_swatch.as_mut() {
            popup.keyboard = true;
        }
        if let Some(window) = self.window.as_ref() {
            window.invalidate();
        }
    }

    /// `SetTabColor`: colours the active tab, or clears its colour with
    /// `None`. A value that is not a hex colour is logged and ignored.
    pub(crate) fn set_active_tab_color(&mut self, color: Option<&str>) {
        let Some(tab) = self.active_tab_id() else {
            return;
        };
        let hex = match color {
            None => None,
            Some(color) => match crate::termwindow::tgz_tab_colors::parse_hex(color) {
                Some(_) => Some(color.to_ascii_lowercase()),
                None => {
                    log::warn!("SetTabColor: {color:?} is not a #rrggbb colour");
                    return;
                }
            },
        };
        self.apply_swatch(&SwatchTarget::TabBg(tab), hex);
        if let Some(window) = self.window.as_ref() {
            window.invalidate();
        }
    }

    fn active_tab_id(&self) -> Option<TabId> {
        Some(
            Mux::get()
                .get_active_tab_for_window(self.mux_window_id)?
                .tab_id(),
        )
    }

    /// The colour `target` has now, as `#rrggbb`.
    fn swatch_current(&self, target: &SwatchTarget) -> Option<String> {
        match target {
            SwatchTarget::TabBg(tab) => self.tab_colors.borrow().get(*tab)?.bg.clone(),
            SwatchTarget::TabFg(tab) => self.tab_colors.borrow().get(*tab)?.fg.clone(),
            SwatchTarget::Group(id) => self.tab_groups.borrow().color_of(id).map(str::to_string),
        }
    }

    /// The folder a tab's colour is remembered by: its project root, else
    /// the folder its active pane is in. Cached lookups only.
    pub(crate) fn tab_color_dir(&self, tab: TabId) -> Option<String> {
        let tab = Mux::get().get_tab(tab)?;
        let cwd = super::pane_probe_dir(&tab.get_active_pane()?, &self.config)?;
        let dir = self.tab_group_root(&cwd).unwrap_or(cwd);
        Some(dir.to_string_lossy().into_owned())
    }

    /// Takes back folder colours for tabs seen for the first time, and
    /// forgets closed ones. Called once per paint, like `sync_tab_groups`.
    pub(super) fn sync_tab_colors(&self) {
        let ids = self.mux_tab_ids();
        let pending: Vec<TabId> = {
            let store = self.tab_colors.borrow();
            ids.iter()
                .copied()
                .filter(|tab| store.needs_dir(*tab))
                .collect()
        };
        let dirs: Vec<(TabId, Option<String>)> = pending
            .into_iter()
            .map(|tab| (tab, self.tab_color_dir(tab)))
            .collect();
        let mut store = self.tab_colors.borrow_mut();
        for (tab, dir) in dirs {
            store.adopt(tab, dir.as_deref());
        }
        store.prune(&ids);
    }

    /// Gives `target` the colour `hex` (`None` = back to inherited) and
    /// remembers it.
    fn apply_swatch(&mut self, target: &SwatchTarget, hex: Option<String>) {
        match target {
            SwatchTarget::TabBg(tab) | SwatchTarget::TabFg(tab) => {
                let dir = self.tab_color_dir(*tab);
                let mut store = self.tab_colors.borrow_mut();
                let mut colors = store.get(*tab).cloned().unwrap_or_default();
                if matches!(target, SwatchTarget::TabBg(_)) {
                    colors.bg = hex;
                } else {
                    colors.fg = hex;
                }
                if store.set(*tab, dir.as_deref(), colors) {
                    crate::termwindow::tgz_ui_state::save_tab_colors_by_dir(store.by_dir());
                }
            }
            SwatchTarget::Group(id) => {
                self.tab_groups.borrow_mut().set_color(id, hex);
                self.save_tab_group_looks();
            }
        }
    }

    /// A click on a cell or on the Default row.
    pub(crate) fn sidebar_swatch_pick(&mut self, at: Option<usize>) {
        let Some(popup) = self.sidebar_swatch.take() else {
            return;
        };
        let hex = at.and_then(|at| color_swatches().get(at).cloned());
        self.apply_swatch(&popup.target, hex);
    }

    /// Keys while the grid is open. True when the key was the grid's.
    pub(crate) fn sidebar_swatch_key(&mut self, key: &KeyCode, mods: Modifiers) -> bool {
        if mods.intersects(Modifiers::CTRL | Modifiers::ALT | Modifiers::SUPER) {
            return false;
        }
        let count = color_swatches().len();
        let Some(popup) = self.sidebar_swatch.as_mut() else {
            return false;
        };
        let columns = SWATCH_COLUMNS as isize;
        let delta = match key {
            KeyCode::Escape => {
                self.sidebar_swatch = None;
                return true;
            }
            KeyCode::Enter | KeyCode::Char(' ') => {
                let at = popup.highlighted;
                self.sidebar_swatch_pick(at);
                return true;
            }
            KeyCode::LeftArrow => -1,
            KeyCode::RightArrow => 1,
            KeyCode::UpArrow => -columns,
            KeyCode::DownArrow => columns,
            _ => return false,
        };
        popup.keyboard = true;
        // `None` (the Default row) sits under the last row of the grid;
        // moving past either end lands on it, moving off it wraps around.
        let next = match popup.highlighted {
            None if delta < 0 => Some(count as isize - 1),
            None => Some(0),
            Some(at) => {
                let next = at as isize + delta;
                (0..count as isize).contains(&next).then_some(next)
            }
        };
        popup.highlighted = next.map(|at| at.clamp(0, count as isize - 1) as usize);
        true
    }

    /// The grid cell under the mouse: `Some(Some(at))`, `Some(None)` on the
    /// Default row, `None` elsewhere. Read off the last hover, so the rows
    /// painted before the grid already preview it.
    fn swatch_hovered(&self) -> Option<Option<usize>> {
        match self.last_ui_item.as_ref().map(|item| &item.item_type) {
            Some(UIItemType::SidebarSwatch { at }) => Some(Some(*at)),
            Some(UIItemType::SidebarSwatchDefault) => Some(None),
            _ => None,
        }
    }

    /// What the open grid would make `target`, for the preview: `None` when
    /// the grid is not on it, `Some(None)` for "Default".
    fn swatch_preview_for(&self, target: &SwatchTarget) -> Option<Option<String>> {
        let popup = self.sidebar_swatch.as_ref()?;
        if &popup.target != target {
            return None;
        }
        let pick = match self.swatch_hovered() {
            Some(hovered) => hovered,
            None if popup.keyboard => popup.highlighted,
            None => return None,
        };
        Some(pick.and_then(|at| color_swatches().get(at).cloned()))
    }

    /// The colours tab `tab` paints with, the grid's preview included.
    pub(super) fn sidebar_tab_row_colors(&self, tab: TabId) -> RowColors {
        let mut own: Option<TabColors> = self.tab_colors.borrow().get(tab).cloned();
        if let Some(bg) = self.swatch_preview_for(&SwatchTarget::TabBg(tab)) {
            own.get_or_insert_with(TabColors::default).bg = bg;
        }
        if let Some(fg) = self.swatch_preview_for(&SwatchTarget::TabFg(tab)) {
            own.get_or_insert_with(TabColors::default).fg = fg;
        }
        let groups = self.tab_groups.borrow();
        let grouping = self.config.sidebar_tab_grouping != config::SidebarTabGrouping::Off;
        let group: Option<GroupId> = grouping.then(|| groups.group_of(tab).cloned()).flatten();
        let group_color: Option<String> = group.as_ref().and_then(|id| {
            match self.swatch_preview_for(&SwatchTarget::Group(id.clone())) {
                Some(preview) => preview,
                None => groups.color_of(id).map(str::to_string),
            }
        });
        tgz_tab_colors::effective(own.as_ref(), group_color.as_deref())
    }

    /// A group's colour for its header dot, the grid's preview included.
    pub(super) fn sidebar_group_color(&self, id: &GroupId) -> Option<LinearRgba> {
        let hex = match self.swatch_preview_for(&SwatchTarget::Group(id.clone())) {
            Some(preview) => preview,
            None => self.tab_groups.borrow().color_of(id).map(str::to_string),
        };
        hex.as_deref().and_then(tgz_tab_colors::parse_hex)
    }

    pub fn paint_sidebar_swatch(
        &mut self,
        layers: &mut TripleLayerQuadAllocator,
    ) -> anyhow::Result<()> {
        let Some(popup) = self.sidebar_swatch.clone() else {
            return Ok(());
        };
        let dpi_scale = (self.dimensions.dpi as f32 / 96.).clamp(1., 2.5);
        let sb = self.sidebar_palette();
        let swatches = color_swatches();
        let rows = swatches.len().div_ceil(SWATCH_COLUMNS);
        let cell = (CELL * dpi_scale).round();
        let pad = (PAD * dpi_scale).round();
        let cell_h = self.render_metrics.cell_size.height as f32;
        let default_h = (cell_h + 8. * dpi_scale).ceil();
        let w = cell * SWATCH_COLUMNS as f32 + pad * 2.;
        let h = cell * rows as f32 + pad * 2. + default_h;
        let win_w = self.dimensions.pixel_width as f32;
        let win_h = self.dimensions.pixel_height as f32;
        let x = (popup.x as f32).min(win_w - w - pad).max(pad);
        let y = if popup.y as f32 + h + pad <= win_h {
            popup.y as f32
        } else {
            (popup.y as f32 - h).max(pad)
        };
        let rect: RectF = euclid::rect(x, y, w, h);

        let ground = opaque(sb.surface);
        let border = opaque(sb.menu_border);
        let accent = sb.focus_ring;
        // A body item first, so a click between cells does not close it.
        self.ui_items.push(UIItem {
            x: x as usize,
            y: y as usize,
            width: w as usize,
            height: h as usize,
            item_type: UIItemType::SidebarDropdownBody,
        });
        let highlighted = popup.highlighted;
        let keyboard = popup.keyboard;
        let hover_now = self.swatch_hovered();
        self.paint_swatch_grid(
            layers,
            rect,
            pad,
            cell,
            &swatches,
            ground,
            border,
            accent,
            |at, _| match hover_now {
                Some(hovered) => hovered == Some(at),
                None => highlighted == Some(at),
            },
            |at| UIItemType::SidebarSwatch { at },
        )?;

        // The "Default" row under the grid.
        let label = match popup.target {
            SwatchTarget::TabFg(_) => "Auto (readable)",
            _ => "Default",
        };
        let row_y = y + pad + cell * rows as f32;
        let row_x = x + pad;
        let row_w = w - pad * 2.;
        let row_lit = match hover_now {
            Some(hovered) => hovered.is_none(),
            None => keyboard && highlighted.is_none(),
        };
        let current_is_default = self.swatch_current(&popup.target).is_none();
        if row_lit {
            self.sidebar_rounded_fill(
                layers,
                0,
                euclid::rect(
                    row_x,
                    row_y + 2. * dpi_scale,
                    row_w,
                    default_h - 4. * dpi_scale,
                ),
                6. * dpi_scale,
                opaque(lerp_rgba(sb.surface, sb.text_active, 0.12)),
            )?;
        }
        let text = if current_is_default {
            format!("\u{f00c}  {label}")
        } else {
            format!("\u{f0e2}  {label}")
        };
        self.paint_chrome_text(
            layers,
            &text,
            row_x + 6. * dpi_scale,
            row_y + (default_h - cell_h) * 0.5,
            row_w - 12. * dpi_scale,
            sb.text_active,
            false,
        )?;
        self.ui_items.push(UIItem {
            x: row_x as usize,
            y: row_y as usize,
            width: row_w as usize,
            height: default_h as usize,
            item_type: UIItemType::SidebarSwatchDefault,
        });
        Ok(())
    }
}
