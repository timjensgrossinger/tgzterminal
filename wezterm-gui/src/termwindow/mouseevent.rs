use crate::agent_herd::AgentKey;
use crate::tabbar::TabBarItem;
use crate::termwindow::render::sidebar::pane_toolbelt_dragged_offset;
use crate::termwindow::{
    tgz_ui_state, AgentLaunchMenuState, AgentRowAction, CloseTabMenuAction, CloseTabMenuState,
    CloseTabSource, CopySource, ExpandedMenuRow, GuiWin, MouseCapture, PaneCopyAction,
    PaneCopyMenuState, PaneToolbeltAction, PositionedSplit, SidebarContextAction,
    SidebarContextMenuKind, SidebarContextMenuState, SshLaunchMenuState, TermWindowNotif, UIItem,
    UIItemType, TMB,
};
use ::window::{
    CursorIcon, MouseButtons as WMB, MouseEvent, MouseEventKind as WMEK, MousePress,
    WindowDecorations, WindowOps, WindowState,
};
use config::keyassignment::{
    ClipboardCopyDestination, KeyAssignment, MouseEventTrigger, SpawnTabDomain,
};
use config::MouseEventAltScreen;
use mux::pane::{Pane, PaneId, WithPaneLines};
use mux::tab::SplitDirection;
use mux::Mux;
use mux_lua::MuxPane;
use std::convert::TryInto;
use std::ops::Sub;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use termwiz::hyperlink::Hyperlink;
use termwiz::surface::Line;
use wezterm_dynamic::ToDynamic;
use wezterm_open_url::open_url;
use wezterm_term::input::{MouseButton, MouseEventKind as TMEK};
use wezterm_term::{ClickPosition, KeyCode, KeyModifiers, LastMouseClick, StableRowIndex};

impl super::TermWindow {
    fn resolve_ui_item(&self, event: &MouseEvent) -> Option<UIItem> {
        let x = event.coords.x;
        let y = event.coords.y;
        self.ui_items
            .iter()
            .rev()
            .find(|item| item.hit_test(x, y))
            .cloned()
    }

    fn leave_ui_item(&mut self, item: &UIItem) {
        match item.item_type {
            UIItemType::TabBar(_) => {
                self.update_title_post_status();
            }
            UIItemType::SidebarTab { .. }
            | UIItemType::ModalBackdrop
            | UIItemType::TabPaletteRow { .. }
            | UIItemType::DialogButton { .. }
            | UIItemType::SidebarGroupHeader { .. }
            | UIItemType::SidebarGroupDelete { .. }
            | UIItemType::SidebarTabExpand { .. }
            | UIItemType::SidebarPaneRow { .. }
            | UIItemType::SidebarPaneClose { .. }
            | UIItemType::SidebarTabCopy { .. }
            | UIItemType::SidebarTabList
            | UIItemType::SidebarScrollTrack
            | UIItemType::SidebarScrollThumb
            | UIItemType::CloseTab(_)
            | UIItemType::SidebarCloseTab(_)
            | UIItemType::CloseTabMenuItem { .. }
            | UIItemType::SidebarContextMenuItem { .. }
            | UIItemType::SidebarSwatch { .. }
            | UIItemType::SidebarSwatchDefault
            | UIItemType::SidebarResize { .. }
            | UIItemType::DiffPanelResize { .. }
            | UIItemType::DiffPanelBody
            | UIItemType::DiffPanelButton(_)
            | UIItemType::DiffPanelFile { .. }
            | UIItemType::DiffPanelChip { .. }
            | UIItemType::FileTreeResize { .. }
            | UIItemType::FileTreeBody
            | UIItemType::FileTreeButton(_)
            | UIItemType::Settings(_)
            | UIItemType::FileTreeRow { .. }
            | UIItemType::FileTreeScrollThumb
            | UIItemType::FileTreeScrollTrack
            | UIItemType::FileTreeMenuItem(_)
            | UIItemType::FileTreePreview
            | UIItemType::FileTreePreviewDivider
            | UIItemType::SidebarSearch
            | UIItemType::SidebarAutoHideToggle
            | UIItemType::SidebarWorktreeButton
            | UIItemType::SidebarDiffPanelButton
            | UIItemType::SidebarToolbeltToggle
            | UIItemType::SidebarSecureInputToggle
            | UIItemType::SidebarAgentLaunchButton
            | UIItemType::SidebarSessionsButton
            | UIItemType::SidebarUsageButton
            | UIItemType::SidebarUsageMenuRow { .. }
            | UIItemType::SidebarAgentMenuItem { .. }
            | UIItemType::SidebarAgentMenuProjectRootToggle
            | UIItemType::SidebarAgentMenuTower
            | UIItemType::SidebarAgentMenuTarget { .. }
            | UIItemType::SidebarAgentMenuResume
            | UIItemType::SidebarAgentMenuResumeSession { .. }
            | UIItemType::SidebarAgentMenuRestoreLastWindow
            | UIItemType::SidebarSessionsSearch
            | UIItemType::SidebarDropdownBody
            | UIItemType::SidebarDropdownScrollTrack
            | UIItemType::SidebarDropdownScrollThumb
            | UIItemType::SidebarAgentSectionHeader
            | UIItemType::SidebarAgentRow { .. }
            | UIItemType::SidebarAgentRowChevron { .. }
            | UIItemType::SidebarAgentAction { .. }
            | UIItemType::SidebarNewTabMenuButton
            | UIItemType::SidebarNewTabButton
            | UIItemType::SidebarFooterEdit(_)
            | UIItemType::SidebarFooterResize(_)
            | UIItemType::SidebarFooterAction(_)
            | UIItemType::SidebarNewTabMenuItem { .. }
            | UIItemType::SidebarSshLaunchButton
            | UIItemType::SidebarSshMenuItem { .. }
            | UIItemType::SidebarSshNewConnection
            | UIItemType::SidebarSearchHit(_)
            | UIItemType::SshSetupField(_)
            | UIItemType::SshSetupOption { .. }
            | UIItemType::SshSetupButton { .. }
            | UIItemType::AssistCard(_)
            | UIItemType::PaneToolbeltButton { .. }
            | UIItemType::PaneToolbeltHandle { .. }
            | UIItemType::PaneCopyMenuItem { .. }
            | UIItemType::SidebarWaitingCounter
            | UIItemType::AboveScrollThumb
            | UIItemType::BelowScrollThumb
            | UIItemType::ScrollThumb
            | UIItemType::Split(_) => {}
        }
    }

    fn enter_ui_item(&mut self, item: &UIItem) {
        match item.item_type {
            UIItemType::TabBar(_) => {}
            UIItemType::SidebarTab { .. }
            | UIItemType::ModalBackdrop
            | UIItemType::TabPaletteRow { .. }
            | UIItemType::DialogButton { .. }
            | UIItemType::SidebarGroupHeader { .. }
            | UIItemType::SidebarGroupDelete { .. }
            | UIItemType::SidebarTabExpand { .. }
            | UIItemType::SidebarPaneRow { .. }
            | UIItemType::SidebarPaneClose { .. }
            | UIItemType::SidebarTabCopy { .. }
            | UIItemType::SidebarTabList
            | UIItemType::SidebarScrollTrack
            | UIItemType::SidebarScrollThumb
            | UIItemType::CloseTab(_)
            | UIItemType::SidebarCloseTab(_)
            | UIItemType::CloseTabMenuItem { .. }
            | UIItemType::SidebarContextMenuItem { .. }
            | UIItemType::SidebarSwatch { .. }
            | UIItemType::SidebarSwatchDefault
            | UIItemType::SidebarResize { .. }
            | UIItemType::DiffPanelResize { .. }
            | UIItemType::DiffPanelBody
            | UIItemType::DiffPanelButton(_)
            | UIItemType::DiffPanelFile { .. }
            | UIItemType::DiffPanelChip { .. }
            | UIItemType::FileTreeResize { .. }
            | UIItemType::FileTreeBody
            | UIItemType::FileTreeButton(_)
            | UIItemType::Settings(_)
            | UIItemType::FileTreeRow { .. }
            | UIItemType::FileTreeScrollThumb
            | UIItemType::FileTreeScrollTrack
            | UIItemType::FileTreeMenuItem(_)
            | UIItemType::FileTreePreview
            | UIItemType::FileTreePreviewDivider
            | UIItemType::SidebarSearch
            | UIItemType::SidebarAutoHideToggle
            | UIItemType::SidebarWorktreeButton
            | UIItemType::SidebarDiffPanelButton
            | UIItemType::SidebarToolbeltToggle
            | UIItemType::SidebarSecureInputToggle
            | UIItemType::SidebarAgentLaunchButton
            | UIItemType::SidebarSessionsButton
            | UIItemType::SidebarUsageButton
            | UIItemType::SidebarUsageMenuRow { .. }
            | UIItemType::SidebarAgentMenuItem { .. }
            | UIItemType::SidebarAgentMenuProjectRootToggle
            | UIItemType::SidebarAgentMenuTower
            | UIItemType::SidebarAgentMenuTarget { .. }
            | UIItemType::SidebarAgentMenuResume
            | UIItemType::SidebarAgentMenuResumeSession { .. }
            | UIItemType::SidebarAgentMenuRestoreLastWindow
            | UIItemType::SidebarSessionsSearch
            | UIItemType::SidebarDropdownBody
            | UIItemType::SidebarDropdownScrollTrack
            | UIItemType::SidebarDropdownScrollThumb
            | UIItemType::SidebarAgentSectionHeader
            | UIItemType::SidebarAgentRow { .. }
            | UIItemType::SidebarAgentRowChevron { .. }
            | UIItemType::SidebarAgentAction { .. }
            | UIItemType::SidebarNewTabMenuButton
            | UIItemType::SidebarNewTabButton
            | UIItemType::SidebarFooterEdit(_)
            | UIItemType::SidebarFooterResize(_)
            | UIItemType::SidebarFooterAction(_)
            | UIItemType::SidebarNewTabMenuItem { .. }
            | UIItemType::SidebarSshLaunchButton
            | UIItemType::SidebarSshMenuItem { .. }
            | UIItemType::SidebarSshNewConnection
            | UIItemType::SidebarSearchHit(_)
            | UIItemType::SshSetupField(_)
            | UIItemType::SshSetupOption { .. }
            | UIItemType::SshSetupButton { .. }
            | UIItemType::AssistCard(_)
            | UIItemType::PaneToolbeltButton { .. }
            | UIItemType::PaneToolbeltHandle { .. }
            | UIItemType::PaneCopyMenuItem { .. }
            | UIItemType::SidebarWaitingCounter
            | UIItemType::AboveScrollThumb
            | UIItemType::BelowScrollThumb
            | UIItemType::ScrollThumb
            | UIItemType::Split(_) => {}
        }
    }

    pub fn mouse_event_impl(&mut self, event: MouseEvent, context: &dyn WindowOps) {
        log::trace!("{:?}", event);
        let pane = match self.get_active_pane_or_overlay() {
            Some(pane) => pane,
            None => return,
        };

        self.current_mouse_event.replace(event.clone());
        if self.update_sidebar_auto_hide_state() {
            context.invalidate();
        }

        let border = self.get_os_border();

        let first_line_offset =
            if self.show_tab_bar && !self.sidebar_is_active() && !self.config.tab_bar_at_bottom {
                self.tab_bar_pixel_height().unwrap_or(0.) as isize
            } else {
                0
            } + border.top.get() as isize;

        let (padding_left, padding_top) = self.padding_left_top();

        let y = (event
            .coords
            .y
            .sub(padding_top as isize)
            .sub(first_line_offset)
            .max(0)
            / self.render_metrics.cell_size.height) as i64;

        let x = (event
            .coords
            .x
            .sub((padding_left + border.left.get() as f32) as isize)
            .max(0) as f32)
            / self.render_metrics.cell_size.width as f32;
        let x = if !pane.is_mouse_grabbed() {
            // Round the x coordinate so that we're a bit more forgiving of
            // the horizontal position when selecting cells
            x.round()
        } else {
            x
        }
        .trunc() as usize;

        let mut y_pixel_offset = event
            .coords
            .y
            .sub(padding_top as isize)
            .sub(first_line_offset);
        if y > 0 {
            y_pixel_offset = y_pixel_offset.max(0) % self.render_metrics.cell_size.height;
        }

        let mut x_pixel_offset = event
            .coords
            .x
            .sub((padding_left + border.left.get() as f32) as isize);
        if x > 0 {
            x_pixel_offset = x_pixel_offset.max(0) % self.render_metrics.cell_size.width;
        }

        self.last_mouse_coords = (x, y);

        let mut capture_mouse = false;

        match event.kind {
            WMEK::Release(ref press) => {
                self.current_mouse_capture = None;
                self.current_mouse_buttons.retain(|p| p != press);
                if press == &MousePress::Left && self.window_drag_position.take().is_some() {
                    self.pressed_ui_item = None;
                    // Completed a window drag
                    return;
                }
                if press == &MousePress::Left {
                    if let Some((item, _)) = self.dragging.take() {
                        let dropped_tab = match &item.item_type {
                            UIItemType::SidebarTab { tab_idx, .. } => Some(*tab_idx),
                            _ => None,
                        };
                        self.pressed_ui_item = None;
                        if matches!(item.item_type, UIItemType::SidebarResize { .. }) {
                            self.finish_sidebar_resize();
                        }
                        if matches!(item.item_type, UIItemType::DiffPanelResize { .. }) {
                            self.finish_diff_panel_resize();
                        }
                        if matches!(item.item_type, UIItemType::FileTreeResize { .. }) {
                            self.finish_file_tree_resize();
                        }
                        if matches!(item.item_type, UIItemType::FileTreeRow { .. }) {
                            self.finish_file_tree_row_drag(&event, context);
                        }
                        if matches!(item.item_type, UIItemType::PaneToolbeltHandle { .. }) {
                            self.finish_pane_toolbelt_drag(context);
                        }
                        // A dropped footer button loses its drag outline.
                        if crate::termwindow::render::sidebar::footer_item_for(&item.item_type)
                            .is_some()
                        {
                            context.invalidate();
                        }
                        if let Some(tab_idx) = dropped_tab {
                            self.sidebar_drop_flash = Some((tab_idx, Instant::now()));
                            *self.has_animation.borrow_mut() = Some(Instant::now());
                            context.invalidate();
                        }
                        if self.update_sidebar_auto_hide_state() {
                            context.invalidate();
                        }
                        // Completed a drag
                        return;
                    }
                }
            }

            WMEK::Press(ref press) => {
                capture_mouse = true;

                // Perform click counting
                let button = mouse_press_to_tmb(press);

                let click_position = ClickPosition {
                    column: x,
                    row: y,
                    x_pixel_offset,
                    y_pixel_offset,
                };

                let click = match self.last_mouse_click.take() {
                    None => LastMouseClick::new(button, click_position),
                    Some(click) => click.add(button, click_position),
                };
                self.last_mouse_click = Some(click);
                self.current_mouse_buttons.retain(|p| p != press);
                self.current_mouse_buttons.push(*press);
            }

            WMEK::Move => {
                if let Some(start) = self.window_drag_position.as_ref() {
                    // Dragging the window
                    // Compute the distance since the initial event
                    let delta_x = start.screen_coords.x - event.screen_coords.x;
                    let delta_y = start.screen_coords.y - event.screen_coords.y;

                    // Now compute a new window position.
                    // We don't have a direct way to get the position,
                    // but we can infer it by comparing the mouse coords
                    // with the screen coords in the initial event.
                    // This computes the original top_left position,
                    // and applies the total drag delta to it.
                    let top_left = ::window::ScreenPoint::new(
                        (start.screen_coords.x - start.coords.x) - delta_x,
                        (start.screen_coords.y - start.coords.y) - delta_y,
                    );
                    // and now tell the window to go there
                    context.set_window_position(top_left);
                    return;
                }

                if let Some((item, start_event)) = self.dragging.take() {
                    self.drag_ui_item(item, start_event, x, y, event, context);
                    return;
                }
            }
            _ => {}
        }

        let prior_ui_item = self.last_ui_item.clone();

        let ui_item = if matches!(self.current_mouse_capture, None | Some(MouseCapture::UI)) {
            let ui_item = self.resolve_ui_item(&event);

            match (self.last_ui_item.take(), &ui_item) {
                (Some(prior), Some(item)) => {
                    if prior != *item || !self.config.use_fancy_tab_bar {
                        self.leave_ui_item(&prior);
                        self.enter_ui_item(item);
                        context.invalidate();
                    }
                }
                (Some(prior), None) => {
                    self.leave_ui_item(&prior);
                    context.invalidate();
                }
                (None, Some(item)) => {
                    self.enter_ui_item(item);
                    context.invalidate();
                }
                (None, None) => {}
            }

            ui_item
        } else {
            None
        };
        let is_left_release = event.kind == WMEK::Release(MousePress::Left);

        // Any press while customizing counts as attention: the Done nudge
        // waits for the user to sit idle again.
        if self.sidebar_footer_edit && matches!(&event.kind, WMEK::Press(_)) {
            self.sidebar_footer_edit_touched = Instant::now();
        }

        if matches!(&event.kind, WMEK::Press(_)) && self.sidebar_search.is_some() {
            let on_search = matches!(
                &ui_item,
                Some(item) if matches!(
                    item.item_type,
                    UIItemType::SidebarSearch
                        | UIItemType::SidebarSearchHit(_)
                        | UIItemType::SidebarDropdownBody
                        | UIItemType::SidebarDropdownScrollTrack
                        | UIItemType::SidebarDropdownScrollThumb
                )
            );
            if !on_search {
                self.sidebar_search = None;
                context.invalidate();
            }
        }

        // A press outside the Agents section ends its keyboard navigation and
        // closes its row menu, wherever the press lands: on other chrome or in
        // the terminal. Otherwise the arrows stay captured by a section the
        // user has plainly left.
        if matches!(&event.kind, WMEK::Press(_)) {
            let on_agents = matches!(
                ui_item.as_ref().map(|item| &item.item_type),
                Some(
                    UIItemType::SidebarAgentSectionHeader
                        | UIItemType::SidebarAgentRow { .. }
                        | UIItemType::SidebarAgentRowChevron { .. }
                        | UIItemType::SidebarAgentAction { .. }
                        | UIItemType::SidebarDropdownBody
                )
            );
            // Any click hands the keyboard back from the sidebar.
            if self.sidebar_kb_focus.take().is_some() {
                context.invalidate();
            }
            if !on_agents {
                let mut state = self.agent_herd_state.borrow_mut();
                if state.nav_active || state.context_menu.is_some() {
                    state.nav_active = false;
                    state.context_menu = None;
                    drop(state);
                    self.dropdown_key_selected = None;
                    context.invalidate();
                }
            }
        }

        // A press on the Worktree panel gives it the keyboard; one anywhere
        // else gives the keyboard back.
        if matches!(&event.kind, WMEK::Press(_)) {
            let on_tree = matches!(
                ui_item.as_ref().map(|item| &item.item_type),
                Some(
                    UIItemType::FileTreeBody
                        | UIItemType::FileTreeRow { .. }
                        | UIItemType::FileTreeButton(_)
                        | UIItemType::FileTreeResize { .. }
                        | UIItemType::FileTreeScrollThumb
                        | UIItemType::FileTreeScrollTrack
                        | UIItemType::FileTreeMenuItem(_)
                        | UIItemType::FileTreePreview
                        | UIItemType::FileTreePreviewDivider
                )
            );
            if self.set_file_tree_focus(on_tree) {
                context.invalidate();
            }
            let on_menu = matches!(
                ui_item.as_ref().map(|item| &item.item_type),
                Some(UIItemType::FileTreeMenuItem(_))
            );
            if !on_menu && self.close_file_tree_menu() {
                context.invalidate();
            }
        }

        // Clicking inside the docked input band focuses the strip and consumes
        // the click; clicking above it releases focus back to the terminal but
        // lets the terminal handle the click.
        // A menu floating over the band gets its own clicks.
        let on_floating_menu = ui_item
            .as_ref()
            .is_some_and(|item| item.item_type.is_floating_menu_part());
        if matches!(&event.kind, WMEK::Press(MousePress::Left)) && !on_floating_menu {
            if let Some(band_top) = self.docked_input_band_top() {
                let y = event.coords.y as f32;
                if y >= band_top {
                    if !self.docked_input.focused {
                        self.docked_input.focused = true;
                        context.invalidate();
                    }
                    return;
                } else if self.docked_input.focused {
                    self.docked_input.focused = false;
                    context.invalidate();
                }
            }
        }

        if matches!(&event.kind, WMEK::Press(_)) && self.pane_copy_menu.is_some() {
            let on_copy_menu = matches!(
                &ui_item,
                Some(item)
                    if matches!(
                        item.item_type,
                        UIItemType::PaneToolbeltButton {
                            action: PaneToolbeltAction::CopyMenu,
                            ..
                        } | UIItemType::PaneCopyMenuItem { .. }
                            | UIItemType::SidebarTabCopy { .. }
                            | UIItemType::SidebarDropdownBody
                    )
            );
            if !on_copy_menu {
                self.pane_copy_menu = None;
                context.invalidate();
            }
        }

        if matches!(&event.kind, WMEK::Press(_)) && self.sessions_menu.is_some() {
            let on_sessions_menu = matches!(
                &ui_item,
                Some(item)
                    if matches!(
                        item.item_type,
                        UIItemType::SidebarSessionsButton
                            | UIItemType::SidebarFooterAction(config::SidebarFooterItem::Sessions)
                            | UIItemType::SidebarAgentMenuResume
                            | UIItemType::SidebarAgentMenuResumeSession { .. }
                            | UIItemType::SidebarAgentMenuRestoreLastWindow
                            | UIItemType::SidebarSessionsSearch
                            | UIItemType::SidebarDropdownBody
                            | UIItemType::SidebarDropdownScrollTrack
                            | UIItemType::SidebarDropdownScrollThumb
                    )
            );
            if !on_sessions_menu {
                self.sessions_menu = None;
                context.invalidate();
            }
        }

        if matches!(&event.kind, WMEK::Press(_)) && self.agent_launch_menu.is_some() {
            let on_launch_menu = matches!(
                &ui_item,
                Some(item)
                    if matches!(
                        item.item_type,
                        UIItemType::SidebarAgentLaunchButton
                            | UIItemType::SidebarAgentMenuItem { .. }
                            | UIItemType::SidebarAgentMenuProjectRootToggle
                            | UIItemType::SidebarAgentMenuTower
                            | UIItemType::SidebarAgentMenuTarget { .. }
                            | UIItemType::SidebarAgentMenuResume
                            | UIItemType::SidebarAgentMenuResumeSession { .. }
                            | UIItemType::SidebarAgentMenuRestoreLastWindow
                            | UIItemType::SidebarSessionsSearch
                            | UIItemType::SidebarDropdownBody
                            | UIItemType::SidebarDropdownScrollTrack
                            | UIItemType::SidebarDropdownScrollThumb
                            | UIItemType::SidebarAgentSectionHeader
                            | UIItemType::SidebarAgentRow { .. }
                            | UIItemType::SidebarAgentRowChevron { .. }
                            | UIItemType::SidebarAgentAction { .. }
                    )
            );
            if !on_launch_menu {
                self.agent_launch_menu = None;
                context.invalidate();
            }
        }

        if matches!(&event.kind, WMEK::Press(_)) && self.new_tab_menu.is_some() {
            let on_new_tab_menu = matches!(
                &ui_item,
                Some(item)
                    if matches!(
                        item.item_type,
                        UIItemType::SidebarNewTabMenuButton
                            | UIItemType::SidebarNewTabButton
                            | UIItemType::SidebarNewTabMenuItem { .. }
                            | UIItemType::SidebarContextMenuItem {
                                action: SidebarContextAction::ShowLauncher
                                    | SidebarContextAction::ShowPaneLayouts
                                    | SidebarContextAction::OpenUserPaneLayout(_)
                            }
                            | UIItemType::SidebarDropdownBody
                    )
            );
            if !on_new_tab_menu {
                self.new_tab_menu = None;
                context.invalidate();
            }
        }

        if matches!(&event.kind, WMEK::Press(_)) && self.close_tab_menu.is_some() {
            let on_close_tab_menu = matches!(
                &ui_item,
                Some(item)
                    if matches!(
                        item.item_type,
                        UIItemType::CloseTab(_)
                            | UIItemType::SidebarCloseTab(_)
                            | UIItemType::CloseTabMenuItem { .. }
                            | UIItemType::SidebarDropdownBody
                    )
            );
            if !on_close_tab_menu {
                self.close_tab_menu = None;
                context.invalidate();
            }
        }

        if matches!(&event.kind, WMEK::Press(_)) && self.sidebar_context_menu.is_some() {
            let on_context_menu = matches!(
                &ui_item,
                Some(item)
                    if matches!(
                        item.item_type,
                        UIItemType::SidebarContextMenuItem { .. }
                            | UIItemType::SidebarDropdownBody
                            | UIItemType::SidebarFooterEdit(
                                crate::termwindow::FooterEditAction::Add
                            )
                            | UIItemType::SidebarFooterAction(
                                config::SidebarFooterItem::Layouts
                            )
                    )
            );
            if !on_context_menu {
                self.sidebar_context_menu = None;
                context.invalidate();
            }
        }

        if matches!(&event.kind, WMEK::Press(_)) && self.sidebar_swatch.is_some() {
            let on_swatch = matches!(
                &ui_item,
                Some(item)
                    if matches!(
                        item.item_type,
                        UIItemType::SidebarSwatch { .. }
                            | UIItemType::SidebarSwatchDefault
                            | UIItemType::SidebarDropdownBody
                    )
            );
            if !on_swatch {
                self.sidebar_swatch = None;
                context.invalidate();
            }
        }

        if matches!(&event.kind, WMEK::Press(_)) && self.usage_menu.is_some() {
            let on_usage_menu = matches!(
                &ui_item,
                Some(item)
                    if matches!(
                        item.item_type,
                        UIItemType::SidebarUsageButton
                            | UIItemType::SidebarFooterAction(config::SidebarFooterItem::Usage)
                            | UIItemType::SidebarUsageMenuRow { .. }
                            | UIItemType::SidebarDropdownBody
                    )
            );
            if !on_usage_menu {
                self.usage_menu = None;
                context.invalidate();
            }
        }

        if matches!(&event.kind, WMEK::Press(_)) && self.ssh_launch_menu.is_some() {
            let on_ssh_menu = matches!(
                &ui_item,
                Some(item)
                    if matches!(
                        item.item_type,
                        UIItemType::SidebarSshLaunchButton
                            | UIItemType::SidebarFooterAction(
                                config::SidebarFooterItem::Mosh | config::SidebarFooterItem::Et
                            )
                            | UIItemType::SidebarSshMenuItem { .. }
                            | UIItemType::SidebarSshNewConnection
                            | UIItemType::SidebarDropdownBody
                            | UIItemType::SidebarDropdownScrollTrack
                            | UIItemType::SidebarDropdownScrollThumb
                    )
            );
            if !on_ssh_menu {
                self.ssh_launch_menu = None;
                context.invalidate();
            }
        }

        if let Some(item) = ui_item.clone() {
            if capture_mouse {
                self.current_mouse_capture = Some(MouseCapture::UI);
            }
            self.mouse_event_ui_item(item, pane, y, event, context);
        } else if matches!(
            self.current_mouse_capture,
            None | Some(MouseCapture::TerminalPane(_))
        ) {
            self.mouse_event_terminal(
                pane,
                ClickPosition {
                    column: x,
                    row: y,
                    x_pixel_offset,
                    y_pixel_offset,
                },
                event,
                context,
                capture_mouse,
            );
        }

        if prior_ui_item != ui_item {
            self.update_title_post_status();
        }
        if is_left_release {
            self.pressed_ui_item = None;
            context.invalidate();
        }
    }

    pub fn mouse_leave_impl(&mut self, context: &dyn WindowOps) {
        let last_x = self.current_mouse_event.take().map(|event| event.coords.x);
        if self.sidebar_auto_hide_open
            && self.sidebar_leave_collapses(last_x)
            && self.schedule_sidebar_auto_hide_close()
        {
            context.invalidate();
        }
        self.clear_secret_reveal();
        self.update_title();
        context.set_cursor(Some(CursorIcon::Default));
        context.invalidate();
    }

    fn drag_split(
        &mut self,
        mut item: UIItem,
        split: PositionedSplit,
        start_event: MouseEvent,
        x: usize,
        y: i64,
        context: &dyn WindowOps,
    ) {
        let mux = Mux::get();
        let tab = match mux.get_active_tab_for_window(self.mux_window_id) {
            Some(tab) => tab,
            None => return,
        };
        let delta = match split.direction {
            SplitDirection::Horizontal => (x as isize).saturating_sub(split.left as isize),
            SplitDirection::Vertical => (y as isize).saturating_sub(split.top as isize),
        };

        if delta != 0 {
            tab.resize_split_by(split.index, delta);
            if let Some(split) = tab.iter_splits().into_iter().nth(split.index) {
                item.item_type = UIItemType::Split(split);
                context.invalidate();
            }
        }
        self.dragging.replace((item, start_event));
    }

    fn drag_scroll_thumb(
        &mut self,
        item: UIItem,
        start_event: MouseEvent,
        event: MouseEvent,
        _context: &dyn WindowOps,
    ) {
        let pane = match self.get_active_pane_or_overlay() {
            Some(pane) => pane,
            None => return,
        };

        let dims = pane.get_dimensions();
        let current_viewport = self.get_viewport(pane.pane_id());

        // Same geometry the pill was painted and hit-tested with; `item` is
        // the grab box as it was when the drag started, so the thumb moves by
        // exactly the distance the pointer has.
        let Some(geometry) = self.scroll_bar_geometry(&*pane, current_viewport) else {
            return;
        };
        let thumb_top =
            geometry.dragged_thumb_top(item.y, event.coords.y.saturating_sub(start_event.coords.y));
        let row = geometry.scroll_top_for(thumb_top, &dims, current_viewport);
        self.set_viewport(pane.pane_id(), Some(row), dims);
        self.dragging.replace((item, start_event));
    }

    fn drag_ui_item(
        &mut self,
        item: UIItem,
        start_event: MouseEvent,
        x: usize,
        y: i64,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        match item.item_type {
            UIItemType::Split(split) => {
                self.drag_split(item, split, start_event, x, y, context);
            }
            UIItemType::ScrollThumb => {
                self.drag_scroll_thumb(item, start_event, event, context);
            }
            UIItemType::SidebarResize { start_width } => {
                self.drag_sidebar_resize(start_width, start_event, event, context);
            }
            UIItemType::DiffPanelResize { edge, .. } => {
                self.drag_diff_panel_resize(edge, item, start_event, event, context);
            }
            UIItemType::FileTreeResize { .. } => {
                self.drag_file_tree_resize(item, start_event, event, context);
            }
            UIItemType::FileTreeRow { .. } => {
                self.drag_file_tree_row(item, start_event, event, context);
            }
            UIItemType::FileTreeScrollThumb => {
                self.drag_file_tree_scroll_thumb(item, start_event, event, context);
            }
            UIItemType::FileTreePreviewDivider => {
                self.drag_file_tree_preview_divider(item, start_event, event, context);
            }
            UIItemType::SidebarScrollThumb => {
                self.drag_sidebar_scroll_thumb(item, start_event, event, context);
            }
            UIItemType::SidebarDropdownScrollThumb => {
                self.drag_sidebar_dropdown_thumb(item, start_event, event, context);
            }
            UIItemType::SidebarTab { tab_idx, .. } => {
                self.drag_sidebar_tab(item, tab_idx, start_event, event, context);
            }
            UIItemType::PaneToolbeltHandle { .. } => {
                self.drag_pane_toolbelt(item, start_event, event, context);
            }
            UIItemType::SidebarWorktreeButton
            | UIItemType::SidebarDiffPanelButton
            | UIItemType::SidebarToolbeltToggle
            | UIItemType::SidebarSecureInputToggle
            | UIItemType::SidebarAgentLaunchButton
            | UIItemType::SidebarSshLaunchButton
            | UIItemType::SidebarNewTabButton
            | UIItemType::SidebarFooterAction(_) => {
                self.drag_sidebar_footer_item(item, start_event, event, context);
            }
            UIItemType::SidebarFooterResize(footer_item) => {
                self.drag_sidebar_footer_resize(item, footer_item, start_event, event, context);
            }
            _ => {
                log::error!("drag not implemented for {:?}", item);
            }
        }
    }

    fn mouse_event_ui_item(
        &mut self,
        item: UIItem,
        pane: Arc<dyn Pane>,
        _y: i64,
        mut event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        // macOS has no conversion of its own for ctrl+click, the platform's
        // way of asking for a context menu, so the fork's chrome reads it as
        // a right click everywhere rather than one handler at a time.
        if cfg!(target_os = "macos")
            && event.modifiers.contains(KeyModifiers::CTRL)
            && item.item_type.is_fork_chrome()
        {
            event.kind = match event.kind {
                WMEK::Press(MousePress::Left) => WMEK::Press(MousePress::Right),
                WMEK::Release(MousePress::Left) => WMEK::Release(MousePress::Right),
                kind => kind,
            };
        }
        // While the footer is being customized its buttons are things to
        // drag, not things to press.
        if self.sidebar_footer_edit
            && crate::termwindow::render::sidebar::footer_item_for(&item.item_type).is_some()
        {
            match event.kind {
                WMEK::Press(MousePress::Left) => {
                    self.dragging.replace((item, event));
                }
                // The button's options, of which there is one: out of the
                // footer.
                WMEK::Press(MousePress::Right) => {
                    if let Some(footer_item) =
                        crate::termwindow::render::sidebar::footer_item_for(&item.item_type)
                    {
                        self.open_sidebar_context_menu(
                            SidebarContextMenuKind::FooterItem(footer_item),
                            &event,
                        );
                    }
                }
                _ => {}
            }
            context.set_cursor(Some(CursorIcon::Grab));
            context.invalidate();
            return;
        }
        let is_left_press = event.kind == WMEK::Press(MousePress::Left);
        self.last_ui_item.replace(item.clone());
        if matches!(
            event.kind,
            WMEK::VertScrollLines(_) | WMEK::HorzScrollCols(_)
        ) && matches!(
            item.item_type,
            UIItemType::SidebarAgentSectionHeader
                | UIItemType::SidebarAgentRow { .. }
                | UIItemType::SidebarAgentRowChevron { .. }
                | UIItemType::SidebarAgentAction { .. }
        ) {
            self.mouse_event_sidebar_agent_section_wheel(event, context);
            return;
        }
        if let WMEK::VertScrollLines(n) = event.kind {
            if Self::is_session_dropdown_item(&item.item_type)
                && (self.sessions_menu.is_some()
                    || self.agent_launch_menu.is_some()
                    || self.ssh_launch_menu.is_some())
            {
                // Consumed even when the menu has nothing to scroll: the
                // wheel must not reach whatever the menu covers.
                if self.scroll_sidebar_dropdown(n.into()) {
                    context.invalidate();
                }
                return;
            }
        }
        // A press anywhere that is not an agent action closes an open row menu.
        // A right press on an agent row is that row's own toggle.
        let toggles_row_menu = event.kind == WMEK::Press(MousePress::Right)
            && matches!(item.item_type, UIItemType::SidebarAgentRow { .. });
        if matches!(event.kind, WMEK::Press(_))
            && !toggles_row_menu
            && !matches!(
                item.item_type,
                UIItemType::SidebarAgentAction { .. } | UIItemType::SidebarDropdownBody
            )
        {
            self.agent_herd_state.borrow_mut().context_menu = None;
        }
        if is_left_press {
            self.pressed_ui_item.replace(item.item_type.clone());
            context.invalidate();
        }
        // A button acts on release, and only for a click that began on it.
        if event.kind == WMEK::Release(MousePress::Left)
            && item.item_type.release_needs_matching_press()
            && self.pressed_ui_item.as_ref() != Some(&item.item_type)
        {
            context.invalidate();
            return;
        }
        match item.item_type {
            UIItemType::TabBar(item) => {
                self.mouse_event_tab_bar(item, event, context);
            }
            UIItemType::AboveScrollThumb => {
                self.mouse_event_above_scroll_thumb(item, pane, event, context);
            }
            UIItemType::ScrollThumb => {
                self.mouse_event_scroll_thumb(item, pane, event, context);
            }
            UIItemType::BelowScrollThumb => {
                self.mouse_event_below_scroll_thumb(item, pane, event, context);
            }
            UIItemType::Split(split) => {
                self.mouse_event_split(item, split, event, context);
            }
            UIItemType::CloseTab(idx) => {
                self.mouse_event_close_tab(idx, CloseTabSource::TabBar, &item, event, context);
            }
            UIItemType::SidebarCloseTab(idx) => {
                self.mouse_event_close_tab(idx, CloseTabSource::Sidebar, &item, event, context);
            }
            UIItemType::CloseTabMenuItem { source, action } => {
                self.mouse_event_close_tab_menu_item(source, action, event, context);
            }
            UIItemType::SidebarTab { tab_idx, .. } => {
                self.mouse_event_sidebar_tab(item, tab_idx, event, context);
            }
            UIItemType::ModalBackdrop
            | UIItemType::TabPaletteRow { .. }
            | UIItemType::DialogButton { .. } => {
                self.mouse_event_modal(&item.item_type, &event, context);
            }
            UIItemType::SidebarGroupDelete { group_idx } => {
                context.set_cursor(Some(CursorIcon::Default));
                if event.kind == WMEK::Press(MousePress::Right) {
                    self.open_sidebar_context_menu(
                        SidebarContextMenuKind::Group { group_idx },
                        &event,
                    );
                }
                if event.kind == WMEK::Release(MousePress::Left) {
                    self.pressed_ui_item = None;
                    let id = self
                        .tab_groups
                        .borrow()
                        .groups()
                        .get(group_idx)
                        .map(|group| group.id.clone());
                    if let Some(id) = id {
                        self.delete_tab_group(id, false);
                    }
                }
                context.invalidate();
            }
            UIItemType::SidebarGroupHeader { group_idx } => {
                if event.kind == WMEK::Press(MousePress::Right) {
                    self.open_sidebar_context_menu(
                        SidebarContextMenuKind::Group { group_idx },
                        &event,
                    );
                }
                if event.kind == WMEK::Release(MousePress::Left) {
                    self.pressed_ui_item = None;
                    let mut groups = self.tab_groups.borrow_mut();
                    if let Some(id) = groups.groups().get(group_idx).map(|g| g.id.clone()) {
                        groups.toggle_collapsed(&id);
                    }
                }
                context.invalidate();
            }
            UIItemType::SidebarTabExpand { tab_idx } => {
                self.mouse_event_sidebar_tab_expand(tab_idx, event, context);
            }
            UIItemType::SidebarPaneRow { pane_id } => {
                self.mouse_event_sidebar_pane_row(pane_id, event, context);
            }
            UIItemType::SidebarPaneClose { pane_id } => {
                self.mouse_event_sidebar_pane_close(pane_id, event, context);
            }
            UIItemType::SidebarTabCopy { tab_idx } => {
                self.mouse_event_sidebar_tab_copy(tab_idx, item, event, context);
            }
            UIItemType::SidebarTabList => {
                self.mouse_event_sidebar_tab_list(event, context);
            }
            UIItemType::SidebarFooterResize(_) => {
                if event.kind == WMEK::Press(MousePress::Left) {
                    self.dragging.replace((item, event));
                }
                context.set_cursor(Some(CursorIcon::EwResize));
                context.invalidate();
            }
            UIItemType::SidebarFooterEdit(action) => {
                if event.kind == WMEK::Release(MousePress::Left) {
                    self.pressed_ui_item = None;
                    match action {
                        crate::termwindow::FooterEditAction::Done => {
                            self.finish_sidebar_footer_edit()
                        }
                        crate::termwindow::FooterEditAction::Reset => {
                            self.sidebar_footer_custom = None;
                            self.sidebar_footer_weights.clear();
                            crate::termwindow::tgz_ui_state::save_sidebar_footer(None);
                            crate::termwindow::tgz_ui_state::save_sidebar_footer_weights(
                                Default::default(),
                            );
                        }
                        // A second click on `+` puts its list away again.
                        crate::termwindow::FooterEditAction::Add => {
                            let open = matches!(
                                self.sidebar_context_menu.take(),
                                Some(SidebarContextMenuState {
                                    kind: SidebarContextMenuKind::FooterAdd,
                                    ..
                                })
                            );
                            if !open {
                                self.sidebar_context_menu = Some(SidebarContextMenuState {
                                    x: item.x,
                                    y: item.y,
                                    kind: SidebarContextMenuKind::FooterAdd,
                                });
                            }
                        }
                    }
                }
                context.invalidate();
            }
            UIItemType::SidebarScrollTrack => {
                self.mouse_event_sidebar_scroll_track(item, event, context);
            }
            UIItemType::SidebarScrollThumb => {
                self.mouse_event_sidebar_scroll_thumb(item, event, context);
            }
            UIItemType::DiffPanelResize { edge, .. } => {
                self.mouse_event_diff_panel_resize(edge, item, event, context);
            }
            UIItemType::DiffPanelBody => {
                self.mouse_event_diff_panel(None, pane, event, context);
            }
            UIItemType::FileTreeResize { .. } => {
                self.mouse_event_file_tree_resize(item, event, context);
            }
            UIItemType::FileTreeBody => {
                self.mouse_event_file_tree(None, event, context);
            }
            UIItemType::FileTreeButton(action) => {
                self.mouse_event_file_tree(Some(Ok(action)), event, context);
            }
            UIItemType::Settings(hit) => {
                context.set_cursor(Some(CursorIcon::Pointer));
                if event.kind == WMEK::Release(MousePress::Left) {
                    self.settings_click(hit);
                }
            }
            UIItemType::FileTreeRow { index } => {
                self.mouse_event_file_tree_row(item, index, event, context);
            }
            UIItemType::FileTreeScrollThumb => {
                self.mouse_event_file_tree_scroll(item, true, event, context);
            }
            UIItemType::FileTreeScrollTrack => {
                self.mouse_event_file_tree_scroll(item, false, event, context);
            }
            UIItemType::FileTreeMenuItem(action) => {
                self.mouse_event_file_tree_menu_item(action, event, context);
            }
            UIItemType::FileTreePreview => {
                self.mouse_event_file_tree_preview(event, context);
            }
            UIItemType::FileTreePreviewDivider => {
                self.mouse_event_file_tree_preview_divider(item, event, context);
            }
            UIItemType::DiffPanelButton(action) => {
                self.mouse_event_diff_panel(Some(Ok(action)), pane, event, context);
            }
            UIItemType::DiffPanelFile { index } => {
                self.mouse_event_diff_panel(Some(Err(index)), pane, event, context);
            }
            UIItemType::DiffPanelChip { index } => {
                if event.kind == WMEK::Release(MousePress::Left) {
                    self.pressed_ui_item = None;
                    self.diff_panel_jump_to_file(index);
                    context.invalidate();
                } else {
                    self.mouse_event_diff_panel(None, pane, event, context);
                }
            }
            UIItemType::SidebarResize { .. } => {
                self.mouse_event_sidebar_resize(item, event, context);
            }
            UIItemType::SidebarSearch => {
                self.mouse_event_sidebar_search(event, context);
            }
            UIItemType::SidebarAutoHideToggle => {
                self.mouse_event_sidebar_autohide_toggle(event, context);
            }
            UIItemType::SidebarWorktreeButton => {
                self.mouse_event_sidebar_worktree_button(pane, event, context);
            }
            UIItemType::SidebarDiffPanelButton => {
                if event.kind == WMEK::Release(MousePress::Left) {
                    self.pressed_ui_item = None;
                    self.toggle_diff_panel_pane(pane.pane_id());
                }
                context.invalidate();
            }
            UIItemType::SidebarToolbeltToggle => {
                if event.kind == WMEK::Release(MousePress::Left)
                    && self.pressed_ui_item.as_ref() == Some(&UIItemType::SidebarToolbeltToggle)
                {
                    self.pressed_ui_item = None;
                    self.toggle_pane_toolbelt_hidden();
                }
                context.invalidate();
            }
            UIItemType::SidebarSecureInputToggle => {
                if event.kind == WMEK::Release(MousePress::Left)
                    && self.pressed_ui_item.as_ref() == Some(&UIItemType::SidebarSecureInputToggle)
                {
                    self.pressed_ui_item = None;
                    self.toggle_secure_keyboard_entry();
                }
                context.invalidate();
            }
            UIItemType::SidebarAgentLaunchButton => {
                self.mouse_event_sidebar_agent_launch_button(item, event, context);
            }
            UIItemType::SidebarSessionsButton => {
                self.mouse_event_sidebar_sessions_button(item, event, context);
            }
            UIItemType::SidebarAgentMenuItem { adapter_id } => {
                self.mouse_event_sidebar_agent_menu_item(&adapter_id, event, context);
            }
            UIItemType::SidebarAgentMenuProjectRootToggle => {
                self.mouse_event_sidebar_agent_menu_project_root_toggle(event, context);
            }
            UIItemType::SidebarAgentMenuTower => {
                self.mouse_event_sidebar_agent_menu_tower(event, context);
            }
            UIItemType::SidebarAgentMenuTarget {
                adapter_id,
                target,
                worktree,
            } => {
                self.mouse_event_sidebar_agent_menu_target(
                    &adapter_id,
                    target,
                    worktree,
                    event,
                    context,
                );
            }
            UIItemType::SidebarAgentMenuResume => {
                self.mouse_event_sidebar_agent_menu_resume(event, context);
            }
            UIItemType::SidebarAgentMenuResumeSession {
                index,
                adapter_id,
                session_id,
            } => {
                self.mouse_event_sidebar_agent_menu_resume_session(
                    index,
                    &adapter_id,
                    &session_id,
                    event,
                    context,
                );
            }
            UIItemType::SidebarAgentMenuRestoreLastWindow => {
                self.mouse_event_sidebar_agent_menu_restore_last_window(event, context);
            }
            UIItemType::SidebarSessionsSearch => {
                if event.kind == WMEK::Release(MousePress::Left) {
                    self.pressed_ui_item = None;
                    self.sessions_menu_search_active = true;
                }
                context.invalidate();
            }
            UIItemType::SidebarDropdownBody => {
                context.set_cursor(Some(CursorIcon::Default));
            }
            UIItemType::SidebarDropdownScrollTrack => {
                self.mouse_event_sidebar_dropdown_scroll_track(item, event, context);
            }
            UIItemType::SidebarDropdownScrollThumb => {
                self.mouse_event_sidebar_dropdown_scroll_thumb(item, event, context);
            }
            UIItemType::SidebarAgentSectionHeader => {
                self.mouse_event_sidebar_agent_section_header(event, context);
            }
            UIItemType::SidebarAgentRow { ref key } => {
                let key = key.clone();
                self.mouse_event_sidebar_agent_row(&key, event, context);
            }
            UIItemType::SidebarAgentRowChevron { ref key } => {
                let key = key.clone();
                self.mouse_event_sidebar_agent_row_chevron(&key, event, context);
            }
            UIItemType::SidebarAgentAction { ref key, action } => {
                let key = key.clone();
                self.mouse_event_sidebar_agent_action(&key, action, event, context);
            }
            UIItemType::SidebarNewTabMenuButton => {
                self.mouse_event_sidebar_new_tab_menu_button(item, event, context);
            }
            UIItemType::SidebarNewTabButton => {
                self.mouse_event_sidebar_new_tab_button(item, event, context);
            }
            UIItemType::SidebarNewTabMenuItem { index } => {
                self.mouse_event_sidebar_new_tab_menu_item(index, event, context);
            }
            UIItemType::SidebarSshLaunchButton => {
                self.mouse_event_sidebar_ssh_launch_button(item, event, context);
            }
            UIItemType::SidebarUsageButton => {
                self.mouse_event_sidebar_usage_button(item, event, context);
            }
            UIItemType::SidebarUsageMenuRow { action } => {
                self.mouse_event_sidebar_usage_menu_row(action, event, context);
            }
            UIItemType::SidebarSearchHit(row) => {
                if event.kind == WMEK::Release(MousePress::Left) {
                    self.pressed_ui_item = None;
                    self.activate_sidebar_search_row(row);
                }
                context.invalidate();
            }
            UIItemType::SidebarSshNewConnection => {
                if event.kind == WMEK::Release(MousePress::Left) {
                    self.pressed_ui_item = None;
                    self.ssh_launch_menu = None;
                    self.open_ssh_setup();
                }
                context.invalidate();
            }
            UIItemType::SshSetupField(_)
            | UIItemType::SshSetupOption { .. }
            | UIItemType::SshSetupButton { .. } => {
                self.mouse_event_ssh_setup(&item.item_type, &event, context);
            }
            UIItemType::AssistCard(hit) => {
                self.mouse_event_assist(hit, &event, context);
            }
            UIItemType::SidebarSshMenuItem { domain_name } => {
                self.mouse_event_sidebar_ssh_menu_item(domain_name, event, context);
            }
            UIItemType::SidebarWaitingCounter => {
                self.mouse_event_sidebar_waiting_counter(event, context);
            }
            UIItemType::SidebarContextMenuItem { action } => {
                self.mouse_event_sidebar_context_menu_item(action, event, context);
            }
            UIItemType::SidebarSwatch { at } => {
                context.set_cursor(Some(CursorIcon::Default));
                if event.kind == WMEK::Release(MousePress::Left) {
                    self.sidebar_swatch_pick(Some(at));
                }
                context.invalidate();
            }
            UIItemType::SidebarSwatchDefault => {
                context.set_cursor(Some(CursorIcon::Default));
                if event.kind == WMEK::Release(MousePress::Left) {
                    self.sidebar_swatch_pick(None);
                }
                context.invalidate();
            }
            UIItemType::SidebarFooterAction(footer_item) => {
                context.set_cursor(Some(CursorIcon::Default));
                if event.kind == WMEK::Release(MousePress::Left) {
                    self.pressed_ui_item = None;
                    self.perform_sidebar_footer_action(footer_item, &item, &pane);
                }
                context.invalidate();
            }
            UIItemType::PaneToolbeltButton { pane_id, action } => {
                self.mouse_event_pane_toolbelt_button(pane_id, action, event, context);
            }
            UIItemType::PaneToolbeltHandle { .. } => {
                self.mouse_event_pane_toolbelt_handle(item, event, context);
            }
            UIItemType::PaneCopyMenuItem { pane_id, action } => {
                self.mouse_event_pane_copy_menu_item(pane_id, action, event, context);
            }
        }
    }

    fn finish_sidebar_resize(&mut self) {
        if let Some(window) = self.window.as_ref().map(|w| w.clone()) {
            let dims = self.dimensions;
            self.apply_dimensions(&dims, None, &window);
        }
    }

    fn drag_sidebar_resize(
        &mut self,
        start_width: usize,
        start_event: MouseEvent,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        let min_width = self.sidebar_collapsed_width().max(140) as isize;
        let border = self.get_os_border();
        let max_width = (self.dimensions.pixel_width / 2).max(min_width as usize) as isize;
        let raw_width = match self.config.sidebar_position {
            config::SidebarPosition::Left => {
                event.coords.x.saturating_sub(border.left.get() as isize)
            }
            config::SidebarPosition::Right => (self.dimensions.pixel_width as isize)
                .saturating_sub(border.right.get() as isize)
                .saturating_sub(event.coords.x),
        };
        let width = raw_width.clamp(min_width, max_width).max(0) as usize;
        context.set_cursor(Some(CursorIcon::EwResize));
        if self.sidebar_drag_width == Some(width) {
            self.dragging.replace((
                UIItem {
                    x: 0,
                    y: 0,
                    width: 0,
                    height: 0,
                    item_type: UIItemType::SidebarResize { start_width },
                },
                start_event,
            ));
            return;
        }
        self.sidebar_drag_width = Some(width);
        self.quad_generation += 1;
        *self.has_animation.borrow_mut() = Some(Instant::now());
        context.invalidate();
        self.dragging.replace((
            UIItem {
                x: 0,
                y: 0,
                width: 0,
                height: 0,
                item_type: UIItemType::SidebarResize { start_width },
            },
            start_event,
        ));
    }

    fn mouse_event_sidebar_resize(
        &mut self,
        item: UIItem,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        context.set_cursor(Some(CursorIcon::EwResize));
        if event.kind == WMEK::Press(MousePress::Left) {
            self.dragging.replace((item, event));
        }
    }

    fn mouse_event_sidebar_tab_expand(
        &mut self,
        tab_idx: usize,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        if event.kind == WMEK::Release(MousePress::Left) {
            self.pressed_ui_item = None;
            self.toggle_sidebar_tab_expanded(tab_idx);
        }
        context.invalidate();
    }

    fn mouse_event_sidebar_pane_row(
        &mut self,
        pane_id: PaneId,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        if event.kind == WMEK::Release(MousePress::Left) {
            self.pressed_ui_item = None;
            let _ = self.activate_sidebar_pane(pane_id);
        }
        context.invalidate();
    }

    fn mouse_event_sidebar_pane_close(
        &mut self,
        pane_id: PaneId,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        if event.kind == WMEK::Release(MousePress::Left) {
            self.pressed_ui_item = None;
            self.close_sidebar_pane(pane_id);
        }
        context.invalidate();
    }

    /// A tab row's Copy icon: left click copies, right click opens the menu.
    ///
    /// Resolves the pane at click time rather than at paint time: a tab's active
    /// pane can change, and a pane can die, while a painted rect waits to be
    /// clicked.
    fn mouse_event_sidebar_tab_copy(
        &mut self,
        tab_idx: usize,
        item: UIItem,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        match event.kind {
            WMEK::Press(MousePress::Right) => {
                // Below the row and hard against the icon, so the menu reads
                // as belonging to the row it came from.
                self.toggle_sidebar_tab_copy_menu(tab_idx, item.x, item.y + item.height)
            }
            WMEK::Release(MousePress::Left) => {
                let pressed_here = self.pressed_ui_item.as_ref() == Some(&item.item_type);
                self.pressed_ui_item = None;
                if pressed_here {
                    self.pane_copy_menu = None;
                    if let Some(pane) = self.sidebar_primary_pane_for_tab_idx(tab_idx) {
                        if let Some(kind) = self.sidebar_copy_kind(&pane) {
                            let action =
                                crate::termwindow::render::sidebar::sidebar_copy_click_action(
                                    &kind,
                                    self.config.pane_toolbelt.shell_copy_click,
                                    self.config.pane_toolbelt.agent_copy_click,
                                );
                            self.perform_pane_copy(&pane, &action, CopySource::Button);
                        }
                    }
                }
            }
            _ => {}
        }
        context.invalidate();
    }

    /// Open the copy menu on the tab's pane, or close it when it is already
    /// open on that pane.
    fn toggle_sidebar_tab_copy_menu(&mut self, tab_idx: usize, x: usize, y: usize) {
        let Some(pane) = self.sidebar_primary_pane_for_tab_idx(tab_idx) else {
            self.pane_copy_menu = None;
            return;
        };
        if self
            .pane_copy_menu
            .as_ref()
            .is_some_and(|menu| menu.pane_id == pane.pane_id())
        {
            self.pane_copy_menu = None;
            return;
        }
        self.pane_copy_menu = self.sidebar_copy_kind(&pane).map(|kind| PaneCopyMenuState {
            pane_id: pane.pane_id(),
            x,
            y,
            items: crate::termwindow::render::sidebar::pane_copy_menu_items_with_redacted(
                &kind,
                self.copy_actions_redact(),
            ),
            opens_left: false,
        });
    }

    fn mouse_event_sidebar_worktree_button(
        &mut self,
        pane: Arc<dyn Pane>,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        if event.kind == WMEK::Release(MousePress::Left) {
            self.toggle_file_tree(&pane);
            self.pressed_ui_item = None;
        }
        context.invalidate();
    }

    /// Left-click launches the default agent; right-click opens the picker.
    /// This mirrors the new-tab button, where right-click already means
    /// "show me the alternatives" (see `do_new_tab_button_click`).
    fn mouse_event_sidebar_agent_launch_button(
        &mut self,
        item: UIItem,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        match event.kind {
            WMEK::Release(MousePress::Left) => {
                self.pressed_ui_item = None;
                // A left-click while the menu is open acts as a dismiss, so
                // the button does not re-launch out from under the picker.
                if self.agent_launch_menu.take().is_none() {
                    if let Some(entry) = self.agent_launcher_default() {
                        let invert = event.modifiers.contains(KeyModifiers::ALT);
                        self.launch_agent(&entry, None, invert);
                    } else {
                        // No adapter configured: open the dropdown so the
                        // "Tower" and "Resume session" rows are
                        // still reachable.
                        self.agent_launch_menu = Some(AgentLaunchMenuState {
                            x: item.x,
                            y: item.y,
                            expanded: None,
                            scroll_offset: 0,
                            pinned_top: None,
                        });
                    }
                }
            }
            WMEK::Press(MousePress::Right) => {
                self.agent_launch_menu = match self.agent_launch_menu.take() {
                    Some(_) => None,
                    None => Some(AgentLaunchMenuState {
                        x: item.x,
                        y: item.y,
                        expanded: None,
                        scroll_offset: 0,
                        pinned_top: None,
                    }),
                };
            }
            _ => {}
        }
        context.invalidate();
    }

    /// Clicking an agent row expands (or collapses) its Split pane /
    /// Fullscreen / New tab submenu rather than launching immediately — the
    /// launcher button itself still launches on a plain click, so the fast
    /// path is unaffected.
    fn mouse_event_sidebar_agent_menu_item(
        &mut self,
        adapter_id: &str,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        if event.kind == WMEK::Release(MousePress::Left) {
            self.pressed_ui_item = None;
            if let Some(menu) = self.agent_launch_menu.as_mut() {
                let row = ExpandedMenuRow::Agent(adapter_id.to_string());
                menu.expanded = if menu.expanded.as_ref() == Some(&row) {
                    None
                } else {
                    Some(row)
                };
            }
        }
        context.invalidate();
    }

    /// A Split pane / Fullscreen / New tab row under an expanded agent:
    /// launch that one agent at the explicit target, ignoring both the
    /// configured `open_in` and the Alt-click inversion.
    fn mouse_event_sidebar_agent_menu_target(
        &mut self,
        adapter_id: &str,
        target: config::AgentLaunchTarget,
        worktree: bool,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        if event.kind == WMEK::Release(MousePress::Left) {
            self.agent_launch_menu = None;
            self.pressed_ui_item = None;
            if worktree {
                self.launch_agent_in_worktree_by_id(adapter_id);
            } else {
                self.launch_agent_by_id(adapter_id, Some(target), false);
            }
        }
        context.invalidate();
    }

    /// Chevron beside the sidebar new-tab button: toggles the shell/domain
    /// picker. The `+` label itself is untouched and still spawns a tab.
    /// The sidebar's "+": a left click opens a tab, a right click the menu of
    /// what else can be opened. With no menu to show (it is switched off, or
    /// has no entries) a right click opens the launcher, as it always did.
    fn mouse_event_sidebar_new_tab_button(
        &mut self,
        item: UIItem,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        match event.kind {
            WMEK::Release(MousePress::Left) => {
                self.new_tab_menu = None;
                self.do_new_tab_button_click(MousePress::Left);
            }
            WMEK::Press(MousePress::Middle) => {
                self.do_new_tab_button_click(MousePress::Middle);
            }
            WMEK::Press(MousePress::Right) => {
                if self.new_tab_menu.take().is_none() {
                    if self.new_tab_menu_entries().is_empty() {
                        self.do_new_tab_button_click(MousePress::Right);
                    } else {
                        self.new_tab_menu = Some(AgentLaunchMenuState {
                            x: item.x,
                            y: item.y,
                            expanded: None,
                            scroll_offset: 0,
                            pinned_top: None,
                        });
                    }
                }
            }
            _ => {}
        }
        context.set_cursor(Some(CursorIcon::Default));
        context.invalidate();
    }

    fn mouse_event_sidebar_new_tab_menu_button(
        &mut self,
        item: UIItem,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        if event.kind == WMEK::Release(MousePress::Left) {
            self.pressed_ui_item = None;
            self.new_tab_menu = match self.new_tab_menu.take() {
                Some(_) => None,
                None => Some(AgentLaunchMenuState {
                    x: item.x,
                    y: item.y,
                    expanded: None,
                    scroll_offset: 0,
                    pinned_top: None,
                }),
            };
        }
        context.invalidate();
    }

    fn mouse_event_sidebar_new_tab_menu_item(
        &mut self,
        index: usize,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        if event.kind == WMEK::Release(MousePress::Left) {
            self.new_tab_menu = None;
            self.pressed_ui_item = None;
            self.spawn_new_tab_menu_entry(index);
        }
        context.invalidate();
    }

    /// Sidebar SSH quick-launch button: toggles the dropdown of pre-registered
    /// ssh_domains. Other open menus dismiss themselves through their own
    /// outside-click guards when this click is dispatched.
    fn mouse_event_sidebar_ssh_launch_button(
        &mut self,
        item: UIItem,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        // Left connects to the host the button names; right opens the list
        // of all of them. With no host to name yet (nothing configured,
        // nothing used), left opens the list too, since there is nothing else
        // it could do.
        let open_menu = match event.kind {
            WMEK::Release(MousePress::Left) => {
                self.pressed_ui_item = None;
                if self.ssh_launch_menu.take().is_some() {
                    // The click that dismisses an open menu does only that.
                    false
                } else if let Some((domain_name, _)) = self.ssh_default_host() {
                    self.spawn_ssh_quick_launch_entry(&domain_name);
                    false
                } else {
                    true
                }
            }
            WMEK::Press(MousePress::Right) => self.ssh_launch_menu.take().is_none(),
            _ => false,
        };
        // No host yet: the click sets one up instead of opening an empty
        // dropdown.
        if open_menu && self.ssh_quick_launch_entries().is_empty() {
            self.open_ssh_setup();
        } else if open_menu {
            self.ssh_launch_menu = Some(SshLaunchMenuState {
                x: item.x,
                y: item.y,
                query: String::new(),
                search_active: false,
                scroll_offset: 0,
            });
        }
        context.invalidate();
    }

    /// The `Σ` button in the Agents header: toggles the usage popup.
    fn mouse_event_sidebar_usage_button(
        &mut self,
        item: UIItem,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        if event.kind == WMEK::Release(MousePress::Left) {
            self.pressed_ui_item = None;
            // One dropdown at a time: the sessions menu opens from the button
            // next to this one.
            self.sessions_menu = None;
            self.agent_launch_menu = None;
            self.usage_menu = match self.usage_menu.take() {
                Some(_) => None,
                None => Some(crate::termwindow::tgz_usage_menu::UsageMenuState {
                    x: item.x,
                    y: item.y,
                }),
            };
        }
        context.invalidate();
    }

    /// A line of the usage popup, or a control on one. The popup is for
    /// reading, so a click leaves it open; the graph line opens the full
    /// chart, whose buttons pick its span or fold it back.
    fn mouse_event_sidebar_usage_menu_row(
        &mut self,
        action: crate::termwindow::tgz_usage_menu::UsageRowAction,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        use crate::termwindow::tgz_usage_menu::UsageRowAction;
        if event.kind == WMEK::Release(MousePress::Left) {
            self.pressed_ui_item = None;
            match action {
                UsageRowAction::Inert | UsageRowAction::ChartDay(_) => {}
                UsageRowAction::ExpandGraph => self.usage_graph_expanded = true,
                UsageRowAction::CollapseGraph => self.usage_graph_expanded = false,
                UsageRowAction::SetGraphSpan(days) => self.usage_graph_days = days,
            }
        }
        context.invalidate();
    }

    fn mouse_event_sidebar_ssh_menu_item(
        &mut self,
        domain_name: String,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        if event.kind == WMEK::Release(MousePress::Left) {
            self.pressed_ui_item = None;
            // The search row carries no domain: clicking it leaves the menu
            // open and puts the caret in the field.
            if !domain_name.is_empty() {
                self.ssh_launch_menu = None;
                self.spawn_ssh_quick_launch_entry(&domain_name);
            } else if let Some(menu) = self.ssh_launch_menu.as_mut() {
                menu.search_active = true;
            }
        }
        context.invalidate();
    }

    /// Waiting-queue footer chip: a left-click jumps to the oldest waiting
    /// agent pane, exactly like `CycleWaitingAgent` does. Focusing it acts as
    /// the acknowledge that drops it from the queue.
    fn mouse_event_sidebar_waiting_counter(&mut self, event: MouseEvent, context: &dyn WindowOps) {
        if event.kind == WMEK::Release(MousePress::Left) {
            self.pressed_ui_item = None;
            let oldest = self.waiting_queue().into_iter().next().map(|(id, _)| id);
            if let Some(target) = oldest {
                // `activate_sidebar_pane` rather than `activate_pane_by_id`: it
                // reaches a pane that is not its tab's active one, and it records
                // the acknowledgement immediately instead of leaving the glow up
                // until the next detection pass.
                if !self.activate_sidebar_pane(target) {
                    let _ = self.activate_pane_by_id(target);
                }
            }
        }
        context.invalidate();
    }

    fn mouse_event_sidebar_agent_menu_project_root_toggle(
        &mut self,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        if event.kind == WMEK::Release(MousePress::Left) {
            self.pressed_ui_item = None;
            // Deliberately leaves the menu open: the user can see the tick
            // change and then pick an agent in the same interaction.
            self.toggle_agent_launcher_project_root();
        }
        context.invalidate();
    }

    /// The "Resume session" row: expands the list of past sessions, and starts
    /// the scan that fills it.
    ///
    /// Like the project-root tick this leaves the menu open — expanding it is
    /// the whole point of the click. The scan is kicked here rather than in
    /// paint because paint must not touch the filesystem; it self-throttles, so
    /// toggling the row repeatedly costs nothing.
    fn mouse_event_sidebar_agent_menu_resume(
        &mut self,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        if event.kind == WMEK::Release(MousePress::Left) {
            self.pressed_ui_item = None;
            let resume_row = self.agent_launch_menu_resume_row();
            let expand = match self.agent_launch_menu.as_mut() {
                Some(menu) => {
                    let already = menu.expanded.as_ref() == Some(&ExpandedMenuRow::ResumeSessions);
                    menu.expanded = (!already).then_some(ExpandedMenuRow::ResumeSessions);
                    if !already {
                        // The sessions hang below this row, and in a list
                        // this long they would start out of view: bring the
                        // row to the top. Paint clamps it to what can scroll.
                        menu.scroll_offset = resume_row;
                    }
                    !already
                }
                None => false,
            };
            if expand {
                self.kick_agent_session_scan();
            }
        }
        context.invalidate();
    }

    /// One past session: resume it, honoring the configured launch placement the
    /// same way a fresh launch does.
    fn mouse_event_sidebar_agent_menu_resume_session(
        &mut self,
        index: usize,
        adapter_id: &str,
        session_id: &str,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        if event.kind == WMEK::Release(MousePress::Left) {
            self.close_sidebar_session_menus();
            self.pressed_ui_item = None;
            self.resume_agent_session(index, adapter_id, session_id, None);
        }
        context.invalidate();
    }

    /// Close both dropdowns that can host a session row.
    ///
    /// The resume and restore rows are painted by the launcher dropdown and by
    /// the sessions dropdown alike, so their handlers cannot know which one they
    /// were clicked in. Clearing both is correct either way and keeps a stale
    /// anchor from painting an empty menu.
    fn close_sidebar_session_menus(&mut self) {
        self.agent_launch_menu = None;
        self.sessions_menu = None;
    }

    /// Items painted inside the launcher or the sessions dropdown — the two
    /// menus that scroll. A wheel over any of them scrolls the open one.
    fn is_session_dropdown_item(item_type: &UIItemType) -> bool {
        matches!(
            item_type,
            UIItemType::SidebarAgentMenuItem { .. }
                | UIItemType::SidebarAgentMenuProjectRootToggle
                | UIItemType::SidebarAgentMenuTower
                | UIItemType::SidebarAgentMenuTarget { .. }
                | UIItemType::SidebarAgentMenuResume
                | UIItemType::SidebarAgentMenuResumeSession { .. }
                | UIItemType::SidebarAgentMenuRestoreLastWindow
                | UIItemType::SidebarSessionsSearch
                | UIItemType::SidebarSshMenuItem { .. }
                | UIItemType::SidebarSshNewConnection
                | UIItemType::SidebarDropdownBody
                | UIItemType::SidebarDropdownScrollTrack
                | UIItemType::SidebarDropdownScrollThumb
        )
    }

    fn mouse_event_sidebar_dropdown_scroll_track(
        &mut self,
        item: UIItem,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        if event.kind == WMEK::Press(MousePress::Left) {
            if self.page_sidebar_dropdown_toward(event.coords.y) {
                context.invalidate();
            }
        }
        self.pressed_ui_item.replace(item.item_type);
        context.set_cursor(Some(CursorIcon::Default));
    }

    fn mouse_event_sidebar_dropdown_scroll_thumb(
        &mut self,
        item: UIItem,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        if event.kind == WMEK::Press(MousePress::Left) {
            self.pressed_ui_item.replace(item.item_type.clone());
            self.dragging.replace((item, event));
        }
        context.set_cursor(Some(CursorIcon::Default));
    }

    fn drag_sidebar_dropdown_thumb(
        &mut self,
        item: UIItem,
        start_event: MouseEvent,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        let drag_delta_y = event.coords.y.saturating_sub(start_event.coords.y);
        let thumb_top = item.y as isize + drag_delta_y;
        if self.scroll_sidebar_dropdown_thumb_to(thumb_top) {
            context.invalidate();
        }
        self.dragging.replace((item, start_event));
    }

    /// Open or close the sessions dropdown.
    ///
    /// Left-click, unlike the agent launch button beside it: this button does
    /// nothing but open a menu, so there is no "act immediately" behaviour for a
    /// left-click to collide with. Opening also kicks the recent-session scan,
    /// so the lower group is populated by the time the menu is painted rather
    /// than sitting on `Scanning…` until something else happens to scan.
    fn mouse_event_sidebar_sessions_button(
        &mut self,
        item: UIItem,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        if event.kind == WMEK::Release(MousePress::Left) {
            self.pressed_ui_item = None;
            // The two dropdowns are mutually exclusive; leaving the launcher
            // open behind this one would paint both.
            self.agent_launch_menu = None;
            self.sessions_menu = match self.sessions_menu.take() {
                Some(_) => None,
                None => {
                    self.kick_agent_session_scan();
                    Some(AgentLaunchMenuState {
                        x: item.x,
                        y: item.y,
                        expanded: None,
                        scroll_offset: 0,
                        pinned_top: None,
                    })
                }
            };
        }
        context.invalidate();
    }

    /// Reopen every agent session the previous run's last window had open.
    fn mouse_event_sidebar_agent_menu_restore_last_window(
        &mut self,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        if event.kind == WMEK::Release(MousePress::Left) {
            // Acts on the tab layout, so the menu has no reason to stay open.
            self.close_sidebar_session_menus();
            self.pressed_ui_item = None;
            self.restore_last_window_agent_sessions();
        }
        context.invalidate();
    }

    fn mouse_event_sidebar_agent_menu_tower(&mut self, event: MouseEvent, context: &dyn WindowOps) {
        if event.kind == WMEK::Release(MousePress::Left) {
            self.pressed_ui_item = None;
            // Unlike the project-root tick, this acts on the tab layout, so
            // the menu has no reason to stay open.
            self.agent_launch_menu = None;
            #[cfg(tgz_tower)]
            if self.tower_available() {
                super::tgz_tower::open(self);
            }
        }
        context.invalidate();
    }

    fn drag_sidebar_tab(
        &mut self,
        mut item: UIItem,
        current_idx: usize,
        start_event: MouseEvent,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        let delta_y = event.coords.y.saturating_sub(start_event.coords.y).abs();
        if delta_y < 4 {
            self.dragging.replace((item, start_event));
            return;
        }

        let pointer_y = event.coords.y;
        let target_idx = self
            .ui_items
            .iter()
            .filter_map(|ui_item| match &ui_item.item_type {
                UIItemType::SidebarTab { tab_idx, .. } => {
                    let top = ui_item.y as isize - 4;
                    let bottom = (ui_item.y + ui_item.height) as isize + 4;
                    if pointer_y >= top && pointer_y <= bottom {
                        Some(*tab_idx)
                    } else {
                        None
                    }
                }
                _ => None,
            })
            .next();

        // Dropping on a group's header puts the tab into that group, which is
        // the only way into a folded or an empty one. The mux order follows
        // once the drag ends.
        let grouping_on = self.config.sidebar_tab_grouping != config::SidebarTabGrouping::Off;
        let header_idx = self
            .ui_items
            .iter()
            .filter_map(|ui_item| match &ui_item.item_type {
                UIItemType::SidebarGroupHeader { group_idx }
                    if pointer_y >= ui_item.y as isize
                        && pointer_y <= (ui_item.y + ui_item.height) as isize =>
                {
                    Some(*group_idx)
                }
                _ => None,
            })
            .next()
            .filter(|_| grouping_on && target_idx.is_none());
        if let Some(group_idx) = header_idx {
            let ids = self.mux_tab_ids();
            if let Some(dragged) = ids.get(current_idx).copied() {
                let mut groups = self.tab_groups.borrow_mut();
                if let Some(group) = groups.groups().get(group_idx).map(|g| g.id.clone()) {
                    if groups.group_of(dragged) != Some(&group) {
                        groups.move_tab(dragged, &group);
                        drop(groups);
                        context.invalidate();
                    }
                }
            }
        }

        if let Some(target_idx) = target_idx {
            // Dragging onto a tab of another group joins that group: the
            // mux order alone would be put back by the next group sync.
            if target_idx != current_idx
                && self.config.sidebar_tab_grouping != config::SidebarTabGrouping::Off
            {
                let ids = self.mux_tab_ids();
                if let (Some(dragged), Some(target)) = (ids.get(current_idx), ids.get(target_idx)) {
                    let mut groups = self.tab_groups.borrow_mut();
                    if let Some(group) = groups.group_of(*target).cloned() {
                        if groups.group_of(*dragged) != Some(&group) {
                            groups.move_tab(*dragged, &group);
                        }
                    }
                }
            }
            if target_idx != current_idx && self.move_tab(target_idx).is_ok() {
                item.item_type = UIItemType::SidebarTab {
                    tab_idx: target_idx,
                    active: true,
                };
                self.pressed_ui_item.replace(item.item_type.clone());
                self.last_ui_item.replace(item.clone());
                context.invalidate();
            }
        }

        context.set_cursor(Some(CursorIcon::Default));
        self.dragging.replace((item, start_event));
    }

    fn mouse_event_sidebar_tab(
        &mut self,
        item: UIItem,
        tab_idx: usize,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        match event.kind {
            WMEK::Press(MousePress::Left) => {
                self.activate_tab(tab_idx as isize).ok();
                self.dragging.replace((item, event));
                context.invalidate();
            }
            WMEK::Press(MousePress::Middle) => {
                self.close_specific_tab(tab_idx, true);
            }
            WMEK::Press(MousePress::Right) => {
                self.open_sidebar_context_menu(SidebarContextMenuKind::Tab { tab_idx }, &event);
                context.invalidate();
            }
            WMEK::VertScrollLines(n) => {
                if self.scroll_sidebar_tabs(n.into()) {
                    context.invalidate();
                } else if self.config.mouse_wheel_scrolls_tabs {
                    self.activate_tab_relative(if n < 1 { 1 } else { -1 }, true)
                        .ok();
                }
            }
            _ => {}
        }
        context.set_cursor(Some(CursorIcon::Default));
    }

    fn mouse_event_sidebar_tab_list(&mut self, event: MouseEvent, context: &dyn WindowOps) {
        if let WMEK::VertScrollLines(n) = event.kind {
            if self.scroll_sidebar_tabs(n.into()) {
                context.invalidate();
            }
        }
        // The empty part of the list stands for the sidebar itself.
        if event.kind == WMEK::Press(MousePress::Right) {
            self.open_sidebar_context_menu(SidebarContextMenuKind::Sidebar, &event);
            context.invalidate();
        }
        context.set_cursor(Some(CursorIcon::Default));
    }

    fn drag_sidebar_scroll_thumb(
        &mut self,
        item: UIItem,
        start_event: MouseEvent,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        let drag_delta_y = event.coords.y.saturating_sub(start_event.coords.y);
        let thumb_top = item.y as isize + drag_delta_y;
        if self.scroll_sidebar_thumb_top_to(thumb_top) {
            context.invalidate();
        }
        self.dragging.replace((item, start_event));
    }

    fn mouse_event_sidebar_scroll_track(
        &mut self,
        item: UIItem,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        match event.kind {
            WMEK::Press(MousePress::Left) => {
                if self.scroll_sidebar_tabs_page_toward(event.coords.y) {
                    context.invalidate();
                }
            }
            WMEK::VertScrollLines(n) => {
                if self.scroll_sidebar_tabs(n.into()) {
                    context.invalidate();
                }
            }
            _ => {}
        }
        self.pressed_ui_item.replace(item.item_type);
        context.set_cursor(Some(CursorIcon::Default));
    }

    fn mouse_event_sidebar_scroll_thumb(
        &mut self,
        item: UIItem,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        match event.kind {
            WMEK::Press(MousePress::Left) => {
                self.pressed_ui_item.replace(item.item_type.clone());
                self.dragging.replace((item, event));
            }
            WMEK::VertScrollLines(n) => {
                if self.scroll_sidebar_tabs(n.into()) {
                    context.invalidate();
                }
            }
            _ => {}
        }
        context.set_cursor(Some(CursorIcon::Default));
    }

    fn mouse_event_sidebar_search(&mut self, event: MouseEvent, context: &dyn WindowOps) {
        if event.kind == WMEK::Press(MousePress::Left) {
            self.sidebar_search.get_or_insert_with(Default::default);
            context.invalidate();
        }
        context.set_cursor(Some(CursorIcon::Text));
    }

    /// Pin the sidebar open or let it collapse to its rail, and remember it.
    pub(crate) fn toggle_sidebar_auto_hide(&mut self) {
        let new_val = !self.config.sidebar_auto_hide;

        // Merge the new value into any existing per-window config
        // overrides so every read site of self.config.sidebar_auto_hide
        // picks it up on the next paint.
        use wezterm_dynamic::Value;
        let mut map: std::collections::BTreeMap<Value, Value> = match &self.config_overrides {
            Value::Object(o) => o.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
            _ => Default::default(),
        };
        map.insert(
            Value::String("sidebar_auto_hide".to_string()),
            Value::Bool(new_val),
        );
        self.config_overrides = Value::Object(map.into());

        // Persist across restarts, then rebuild self.config from the
        // overrides. config_was_reloaded relayouts against
        // sidebar_reserved_width(), so the window keeps its size and
        // the pane takes whatever the sidebar leaves: everything but
        // the collapsed rail when hidden, the (drag-resizable)
        // sidebar width less when pinned.
        crate::termwindow::tgz_ui_state::save_sidebar_auto_hide(new_val);
        self.config_was_reloaded();
    }

    /// Put the keyboard in the sidebar's search field, opening a collapsed
    /// sidebar so the field is there to type into.
    pub(crate) fn focus_sidebar_search(&mut self) {
        if self.config.sidebar_auto_hide {
            self.sidebar_auto_hide_open = true;
        }
        self.sidebar_search.get_or_insert_with(Default::default);
        // Past sessions are among what the field finds.
        self.kick_agent_session_scan();
        if let Some(window) = self.window.as_ref() {
            window.invalidate();
        }
    }

    /// A click on a footer button of the library: open the menu it stands
    /// for at the button, or run its action on the active pane.
    fn perform_sidebar_footer_action(
        &mut self,
        footer_item: config::SidebarFooterItem,
        button: &UIItem,
        pane: &Arc<dyn Pane>,
    ) {
        use config::keyassignment::{KeyAssignment, SpawnCommand, SpawnTabDomain};
        use config::SidebarFooterItem as I;
        let (x, y) = (button.x, button.y);
        let split = || SpawnCommand {
            domain: SpawnTabDomain::CurrentPaneDomain,
            ..Default::default()
        };
        let assignment = match footer_item {
            // The menus toggle: the press left an open one alone.
            I::Sessions => {
                let was_open = self.sessions_menu.is_some();
                self.close_floating_menus();
                if !was_open {
                    self.kick_agent_session_scan();
                    self.sessions_menu = Some(AgentLaunchMenuState {
                        x,
                        y,
                        expanded: None,
                        scroll_offset: 0,
                        pinned_top: None,
                    });
                }
                return;
            }
            I::Usage => {
                let was_open = self.usage_menu.is_some();
                self.close_floating_menus();
                if !was_open {
                    self.usage_menu =
                        Some(crate::termwindow::tgz_usage_menu::UsageMenuState { x, y });
                }
                return;
            }
            I::Mosh | I::Et => {
                let was_open = self.ssh_launch_menu.is_some();
                self.close_floating_menus();
                if !was_open {
                    // The host menu, already narrowed to the transport; the
                    // filter is there to be typed over.
                    let query = if footer_item == I::Mosh {
                        ":mosh "
                    } else {
                        ":et "
                    };
                    self.ssh_launch_menu = Some(SshLaunchMenuState {
                        x,
                        y,
                        query: query.to_string(),
                        search_active: true,
                        scroll_offset: 0,
                    });
                }
                return;
            }
            I::AgentLaunch(id) => {
                self.launch_agent_by_id(id, None, false);
                return;
            }
            I::AgentTab(id) => {
                self.launch_agent_by_id(id, Some(config::AgentLaunchTarget::NewTab), false);
                return;
            }
            I::Tower => {
                #[cfg(tgz_tower)]
                if self.tower_available() {
                    super::tgz_tower::open(self);
                }
                return;
            }
            I::Settings => KeyAssignment::ShowSettings,
            I::CommandPalette => KeyAssignment::ActivateCommandPalette,
            I::SplitRight => KeyAssignment::SplitHorizontal(split()),
            I::SplitDown => KeyAssignment::SplitVertical(split()),
            I::Layouts => {
                let was_open = matches!(
                    self.sidebar_context_menu,
                    Some(SidebarContextMenuState {
                        kind: SidebarContextMenuKind::PaneLayouts,
                        ..
                    })
                );
                self.close_floating_menus();
                if !was_open {
                    self.sidebar_context_menu = Some(SidebarContextMenuState {
                        x,
                        y,
                        kind: SidebarContextMenuKind::PaneLayouts,
                    });
                }
                return;
            }
            I::Custom(id) => {
                let Some(custom) = self.config.sidebar_buttons.get(id).cloned() else {
                    return;
                };
                match custom
                    .command
                    .as_deref()
                    .map(str::trim)
                    .filter(|command| !command.is_empty())
                {
                    Some(command) => match shlex::split(command) {
                        Some(args) if !args.is_empty() => {
                            KeyAssignment::SpawnCommandInNewTab(SpawnCommand {
                                args: Some(args),
                                domain: SpawnTabDomain::CurrentPaneDomain,
                                ..Default::default()
                            })
                        }
                        _ => {
                            crate::termwindow::tgz_notify::status(
                                wezterm_toast_notification::ToastNotification {
                                    title: "Sidebar button".to_string(),
                                    message: format!(
                                        "The command of `{id}` has a quote that is never closed"
                                    ),
                                    url: None,
                                    timeout: Some(Duration::from_millis(4000)),
                                },
                            );
                            return;
                        }
                    },
                    None => match custom.action {
                        Some(action) => action,
                        None => return,
                    },
                }
            }
            // These have items and handlers of their own.
            I::Worktree
            | I::Changes
            | I::Toolbelt
            | I::SecureInput
            | I::Agent
            | I::Ssh
            | I::NewTab => return,
        };
        if let Err(err) = self.perform_key_assignment(pane, &assignment) {
            log::error!("sidebar button {footer_item:?}: {err:#}");
        }
    }

    /// Start customizing the footer: its buttons then drag instead of
    /// acting, until "Done" or Esc. Refused, with the reason, while the
    /// layout comes from Lua.
    pub(crate) fn start_sidebar_footer_edit(&mut self) {
        let (rows, from_lua) = self.sidebar_footer_full_rows();
        if from_lua {
            crate::termwindow::tgz_notify::status(wezterm_toast_notification::ToastNotification {
                title: "Sidebar buttons".to_string(),
                message: "The layout is set by `sidebar_footer` in your config; remove that \
                          key to arrange the buttons by dragging"
                    .to_string(),
                url: None,
                timeout: Some(Duration::from_millis(4000)),
            });
            return;
        }
        self.close_floating_menus();
        // The buttons live in the expanded sidebar.
        if self.config.sidebar_auto_hide {
            self.sidebar_auto_hide_open = true;
        }
        self.sidebar_footer_custom = Some(rows);
        self.sidebar_footer_edit = true;
        self.sidebar_footer_edit_touched = Instant::now();
        if let Some(window) = self.window.as_ref() {
            window.invalidate();
        }
    }

    /// Leave footer customizing and remember the arrangement. One that is
    /// the built-in layout again is forgotten instead, so a later change of
    /// the default reaches this user too.
    pub(crate) fn finish_sidebar_footer_edit(&mut self) {
        use crate::termwindow::tgz_footer;
        self.sidebar_footer_edit = false;
        self.dragging = None;
        if self.sidebar_footer_custom.as_ref() == Some(&tgz_footer::default_footer_rows()) {
            self.sidebar_footer_custom = None;
        }
        crate::termwindow::tgz_ui_state::save_sidebar_footer(
            self.sidebar_footer_custom
                .as_ref()
                .map(tgz_footer::rows_to_names),
        );
        crate::termwindow::tgz_ui_state::save_sidebar_footer_weights(
            self.sidebar_footer_weights
                .iter()
                .map(|(item, weight)| (tgz_footer::item_name(*item), *weight))
                .collect(),
        );
        if let Some(window) = self.window.as_ref() {
            window.invalidate();
        }
    }

    /// A footer button on the move: put it where the pointer says, live, the
    /// way a dragged tab row moves.
    fn drag_sidebar_footer_item(
        &mut self,
        item: UIItem,
        start_event: MouseEvent,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        use crate::termwindow::tgz_footer;
        if !self.sidebar_footer_edit {
            return;
        }
        let moved = (event.coords.x - start_event.coords.x).abs()
            + (event.coords.y - start_event.coords.y).abs();
        if moved >= 4 {
            if let Some(dragged) =
                crate::termwindow::render::sidebar::footer_item_for(&item.item_type)
            {
                let (rows, _) = self.sidebar_footer_full_rows();
                let pointer = (event.coords.x as f32, event.coords.y as f32);
                if let Some(target) = tgz_footer::footer_drag_target(
                    &self.sidebar_footer_slots,
                    &rows,
                    dragged,
                    pointer,
                ) {
                    let next = tgz_footer::footer_move_capped(
                        &rows,
                        dragged,
                        target,
                        self.sidebar_footer_max_per_row(),
                    );
                    if next != rows {
                        tgz_footer::settle_weight(&mut self.sidebar_footer_weights, &next, dragged);
                        self.sidebar_footer_custom = Some(next);
                    }
                }
            }
        }
        context.set_cursor(Some(CursorIcon::Grabbing));
        context.invalidate();
        self.dragging.replace((item, start_event));
    }

    /// The boundary between two footer buttons on the move: the button on
    /// its left takes the width asked for, the ones after it give way, and
    /// when they cannot give any more the row's last button moves up a row.
    fn drag_sidebar_footer_resize(
        &mut self,
        item: UIItem,
        footer_item: config::SidebarFooterItem,
        start_event: MouseEvent,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        use crate::termwindow::render::sidebar::FOOTER_GAP;
        use crate::termwindow::tgz_footer::{self, FooterResize};
        if !self.sidebar_footer_edit {
            return;
        }
        let row: Vec<tgz_footer::PaintedSlot> = self
            .sidebar_footer_slots
            .iter()
            .find(|slot| slot.item == footer_item)
            .map(|own| {
                self.sidebar_footer_slots
                    .iter()
                    .filter(|slot| slot.row == own.row)
                    .copied()
                    .collect()
            })
            .unwrap_or_default();
        let min_side = row.first().map_or(1., |slot| slot.h);
        match tgz_footer::footer_resize(
            &row,
            footer_item,
            event.coords.x as f32,
            min_side,
            FOOTER_GAP,
        ) {
            FooterResize::Widths(widths) => {
                // Weights average 1 within the row, so a button that joins
                // it later at weight 1 is an ordinary one.
                let total: f32 = widths.iter().map(|(_, width)| *width).sum();
                if total > 0. {
                    let count = widths.len() as f32;
                    for (button, width) in widths {
                        self.sidebar_footer_weights
                            .insert(button, width / total * count);
                    }
                }
            }
            FooterResize::Overflow(last) => {
                let (rows, _) = self.sidebar_footer_full_rows();
                let next = tgz_footer::footer_move_up_capped(
                    &rows,
                    last,
                    self.sidebar_footer_max_per_row(),
                );
                if next != rows {
                    tgz_footer::settle_weight(&mut self.sidebar_footer_weights, &next, last);
                    self.sidebar_footer_custom = Some(next);
                }
            }
            FooterResize::Nothing => {}
        }
        context.set_cursor(Some(CursorIcon::EwResize));
        context.invalidate();
        self.dragging.replace((item, start_event));
    }

    /// Close every floating menu the fork paints. Returns whether one was
    /// open.
    pub(crate) fn close_floating_menus(&mut self) -> bool {
        let was_open = self.any_floating_menu_open();
        self.pane_copy_menu = None;
        self.agent_launch_menu = None;
        self.sessions_menu = None;
        self.new_tab_menu = None;
        self.close_tab_menu = None;
        self.sidebar_context_menu = None;
        self.ssh_launch_menu = None;
        self.usage_menu = None;
        if let Ok(mut state) = self.agent_herd_state.try_borrow_mut() {
            state.context_menu = None;
        }
        self.close_file_tree_menu();
        self.dropdown_key_selected = None;
        self.dropdown_key_pending_edge = None;
        was_open
    }

    /// Open `menu` from the keyboard, anchored at the button that opens it
    /// with the mouse, or at the window's corner when that button is not on
    /// screen. Opening one closes the others; asking for the open one closes
    /// it.
    pub(crate) fn show_chrome_menu(&mut self, menu: crate::termwindow::ChromeMenu) {
        use crate::termwindow::ChromeMenu;
        let button = match menu {
            ChromeMenu::AgentLaunch => UIItemType::SidebarAgentLaunchButton,
            ChromeMenu::NewTab => UIItemType::SidebarNewTabButton,
            ChromeMenu::Usage => UIItemType::SidebarUsageButton,
            ChromeMenu::Sessions => UIItemType::SidebarSessionsButton,
        };
        let (x, y) = self
            .ui_items
            .iter()
            .find(|item| item.item_type == button)
            .map_or((8, 40), |item| (item.x, item.y));
        let was_open = match menu {
            ChromeMenu::AgentLaunch => self.agent_launch_menu.is_some(),
            ChromeMenu::NewTab => self.new_tab_menu.is_some(),
            ChromeMenu::Usage => self.usage_menu.is_some(),
            ChromeMenu::Sessions => self.sessions_menu.is_some(),
        };
        self.close_floating_menus();
        if !was_open {
            let anchored = || AgentLaunchMenuState {
                x,
                y,
                expanded: None,
                scroll_offset: 0,
                pinned_top: None,
            };
            match menu {
                ChromeMenu::AgentLaunch => self.agent_launch_menu = Some(anchored()),
                ChromeMenu::NewTab => {
                    if self.new_tab_menu_entries().is_empty() {
                        // Nothing to pick from: the launcher is the list.
                        self.show_launcher();
                    } else {
                        self.new_tab_menu = Some(anchored());
                    }
                }
                ChromeMenu::Usage => {
                    self.usage_menu =
                        Some(crate::termwindow::tgz_usage_menu::UsageMenuState { x, y });
                }
                ChromeMenu::Sessions => {
                    self.kick_agent_session_scan();
                    self.sessions_menu = Some(anchored());
                }
            }
        }
        if let Some(window) = self.window.as_ref() {
            window.invalidate();
        }
    }

    /// Arrows, Enter and Esc while a menu is open: move over its rows, pick
    /// one, close it. Returns whether the key was taken.
    pub(crate) fn dropdown_menu_key(&mut self, keycode: &::window::KeyCode) -> bool {
        use ::window::KeyCode as WK;
        if self.sidebar_footer_edit && matches!(keycode, WK::Char('\u{1b}')) {
            self.finish_sidebar_footer_edit();
            return true;
        }
        if !self.any_floating_menu_open() {
            return false;
        }
        let delta: isize = match keycode {
            WK::UpArrow => -1,
            WK::DownArrow => 1,
            WK::Char('\u{1b}') => {
                self.close_floating_menus();
                return true;
            }
            WK::Char('\r') => {
                let Some(item) = self.dropdown_key_selected.as_ref().and_then(|selected| {
                    self.dropdown_key_rows
                        .iter()
                        .find(|item| item.item_type == *selected)
                        .cloned()
                }) else {
                    // Nothing selected: Enter keeps whatever meaning the
                    // menu gives it (the ssh menu connects to the first
                    // match).
                    return false;
                };
                self.click_ui_item(item);
                return true;
            }
            _ => return false,
        };
        let current = self.dropdown_key_selected.as_ref().and_then(|selected| {
            self.dropdown_key_rows
                .iter()
                .position(|item| item.item_type == *selected)
        });
        match dropdown_key_step(self.dropdown_key_rows.len(), current, delta) {
            DropdownKeyStep::Select(idx) => {
                self.dropdown_key_selected = Some(self.dropdown_key_rows[idx].item_type.clone());
            }
            DropdownKeyStep::PastEdge => {
                // One row further, if the list scrolls; the row that comes
                // into view is selected once it has been painted.
                if self.scroll_sidebar_dropdown(-delta) {
                    self.dropdown_key_pending_edge = Some(delta > 0);
                }
            }
            DropdownKeyStep::Nothing => {}
        }
        true
    }

    /// After the menus are painted: drop a selection whose row is gone, and
    /// select the row a key press scrolled into view.
    pub(crate) fn settle_dropdown_key_selection(&mut self) {
        if let Some(bottom) = self.dropdown_key_pending_edge.take() {
            let row = if bottom {
                self.dropdown_key_rows.last()
            } else {
                self.dropdown_key_rows.first()
            };
            let next = row.map(|item| item.item_type.clone());
            if next != self.dropdown_key_selected {
                self.dropdown_key_selected = next;
                // The highlight was painted before this was known.
                if let Some(window) = self.window.as_ref() {
                    window.invalidate();
                }
            }
        }
        if self.dropdown_key_rows.is_empty() {
            self.dropdown_key_selected = None;
        }
    }

    /// Act on `item` as a left click on it would.
    pub(crate) fn click_ui_item(&mut self, item: UIItem) {
        let Some(pane) = self.get_active_pane_or_overlay() else {
            return;
        };
        let Some(window) = self.window.clone() else {
            return;
        };
        let x = (item.x + item.width / 2) as isize;
        let y = (item.y + item.height / 2) as isize;
        for kind in [
            WMEK::Press(MousePress::Left),
            WMEK::Release(MousePress::Left),
        ] {
            let event = MouseEvent {
                kind,
                coords: ::window::Point::new(x, y),
                screen_coords: ::window::ScreenPoint::new(x, y),
                mouse_buttons: ::window::MouseButtons::NONE,
                modifiers: ::window::Modifiers::NONE,
            };
            self.mouse_event_ui_item(item.clone(), Arc::clone(&pane), 0, event, &window);
        }
        self.dropdown_key_selected = None;
    }

    fn mouse_event_sidebar_autohide_toggle(&mut self, event: MouseEvent, context: &dyn WindowOps) {
        let item_type = UIItemType::SidebarAutoHideToggle;
        match event.kind {
            WMEK::Press(MousePress::Left) => {
                self.pressed_ui_item.replace(item_type);
                context.invalidate();
            }
            WMEK::Release(MousePress::Left) => {
                if self.pressed_ui_item.as_ref() == Some(&item_type) {
                    self.toggle_sidebar_auto_hide();

                    self.pressed_ui_item.take();
                    context.invalidate();
                }
            }
            _ => {}
        }
        context.set_cursor(Some(CursorIcon::Default));
    }

    fn mouse_event_pane_toolbelt_handle(
        &mut self,
        item: UIItem,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        if event.kind == WMEK::Press(MousePress::Left) {
            let streak = self
                .last_mouse_click
                .as_ref()
                .map(|click| click.streak)
                .unwrap_or(1);
            if streak >= 2 {
                // Double-click: back to where the config puts it.
                self.pressed_ui_item = None;
                self.pane_toolbelt_drag_start = None;
                if self.pane_toolbelt_offset.take().is_some() {
                    tgz_ui_state::save_pane_toolbelt_offset(None);
                }
                context.invalidate();
            } else if let Some(start) = match &item.item_type {
                // The strip being grabbed, which need not be the focused
                // pane's.
                UIItemType::PaneToolbeltHandle { pane_id } => {
                    self.pane_toolbelt_painted.get(pane_id).copied()
                }
                _ => None,
            } {
                self.pane_toolbelt_drag_start = Some((start, false));
                self.dragging.replace((item, event));
                context.set_cursor(Some(CursorIcon::Grabbing));
                return;
            }
        }
        context.set_cursor(Some(CursorIcon::Grab));
    }

    fn drag_pane_toolbelt(
        &mut self,
        item: UIItem,
        start_event: MouseEvent,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        let Some((start, moved)) = self.pane_toolbelt_drag_start else {
            return;
        };
        let dx = event.coords.x.saturating_sub(start_event.coords.x);
        let dy = event.coords.y.saturating_sub(start_event.coords.y);
        // A click that wobbles a pixel is still a click, not a move. Once the
        // strip has moved it follows the pointer exactly, back to the start
        // included.
        if !moved && dx.abs() < 4 && dy.abs() < 4 {
            self.dragging.replace((item, start_event));
            return;
        }
        self.pane_toolbelt_drag_start = Some((start, true));
        let offset = pane_toolbelt_dragged_offset(&start, (dx as f32, dy as f32));
        context.set_cursor(Some(CursorIcon::Grabbing));
        if self.pane_toolbelt_offset != Some(offset) {
            self.pane_toolbelt_offset = Some(offset);
            context.invalidate();
        }
        self.dragging.replace((item, start_event));
    }

    fn finish_pane_toolbelt_drag(&mut self, context: &dyn WindowOps) {
        let Some((_, moved)) = self.pane_toolbelt_drag_start.take() else {
            return;
        };
        if !moved {
            return;
        }
        if let Some(offset) = self.pane_toolbelt_offset {
            tgz_ui_state::save_pane_toolbelt_offset(Some([offset.right, offset.top]));
        }
        context.set_cursor(Some(CursorIcon::Grab));
        context.invalidate();
    }

    /// Open the copy menu at the pointer for the toolbelt's pane, or close it
    /// when it is already open on that pane.
    fn toggle_pane_toolbelt_copy_menu(&mut self, pane_id: mux::pane::PaneId, event: &MouseEvent) {
        if self
            .pane_copy_menu
            .take()
            .is_some_and(|menu| menu.pane_id == pane_id)
        {
            return;
        }
        let items = Mux::get()
            .get_pane(pane_id)
            .and_then(|pane| self.pane_toolbelt_kind(&pane))
            .map(|kind| {
                crate::termwindow::render::sidebar::pane_copy_menu_items_with_redacted(
                    &kind,
                    self.copy_actions_redact(),
                )
            })
            .unwrap_or_default();
        if !items.is_empty() {
            self.pane_copy_menu = Some(PaneCopyMenuState {
                pane_id,
                x: event.coords.x.max(0) as usize,
                y: event.coords.y.max(0) as usize,
                items,
                opens_left: true,
            });
        }
    }

    fn mouse_event_pane_toolbelt_button(
        &mut self,
        pane_id: mux::pane::PaneId,
        action: PaneToolbeltAction,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        let item_type = UIItemType::PaneToolbeltButton {
            pane_id,
            action: action.clone(),
        };
        match event.kind {
            WMEK::Press(MousePress::Left) => {
                self.pressed_ui_item.replace(item_type);
                context.invalidate();
            }
            WMEK::Press(MousePress::Right) if action == PaneToolbeltAction::CopyMenu => {
                self.toggle_pane_toolbelt_copy_menu(pane_id, &event);
                context.invalidate();
            }
            WMEK::Release(MousePress::Left) => {
                if self.pressed_ui_item.as_ref() == Some(&item_type) {
                    if let Some(pane) = Mux::get().get_pane(pane_id) {
                        match action {
                            PaneToolbeltAction::Interrupt => {
                                if let Err(err) =
                                    pane.key_down(KeyCode::Char('c'), KeyModifiers::CTRL)
                                {
                                    log::warn!("failed to send agent interrupt: {err:#}");
                                } else {
                                    crate::termwindow::tgz_notify::status(
                                        wezterm_toast_notification::ToastNotification {
                                            title: "Agent control".to_string(),
                                            message: "Sent Ctrl-C to the active agent pane"
                                                .to_string(),
                                            url: None,
                                            timeout: Some(Duration::from_millis(1800)),
                                        },
                                    );
                                }
                            }
                            // Left click copies, as the Copy icon on a
                            // tab row does; the choices are on right click.
                            PaneToolbeltAction::CopyMenu => {
                                self.pane_copy_menu = None;
                                // The one `detect_agent_pane` on this path, and
                                // it happens on a click, not in paint.
                                if let Some(kind) = self.pane_toolbelt_kind(&pane) {
                                    let action =
                                        crate::termwindow::render::sidebar::sidebar_copy_click_action(
                                            &kind,
                                            self.config.pane_toolbelt.shell_copy_click,
                                            self.config.pane_toolbelt.agent_copy_click,
                                        );
                                    self.perform_pane_copy(&pane, &action, CopySource::Button);
                                }
                            }
                            PaneToolbeltAction::Compose => {
                                let already_open = self
                                    .get_modal()
                                    .map(|m| {
                                        m.downcast_ref::<crate::termwindow::composer::Composer>()
                                            .is_some()
                                    })
                                    .unwrap_or(false);
                                if already_open {
                                    self.cancel_modal();
                                } else if let Some(modal) =
                                    crate::termwindow::composer::Composer::new(self, &pane)
                                {
                                    self.set_modal(std::rc::Rc::new(modal));
                                }
                            }
                            PaneToolbeltAction::Diff => {
                                self.toggle_diff_panel_pane(pane.pane_id());
                            }
                            PaneToolbeltAction::DockInput => {
                                // The toolbelt only renders on agent panes, so
                                // this button is inherently agent-only.
                                self.toggle_docked_input_pane(pane.pane_id());
                            }
                            PaneToolbeltAction::Attach => {
                                self.agent_attach_pane(&pane);
                            }
                            PaneToolbeltAction::Resume => {
                                self.agent_resume_pane(&pane);
                            }
                            PaneToolbeltAction::OpenLogs => {
                                self.agent_open_logs_for_pane(&pane);
                            }
                        }
                    }
                    self.pressed_ui_item.take();
                    context.invalidate();
                }
            }
            _ => {}
        }
        context.set_cursor(Some(CursorIcon::Default));
    }

    fn mouse_event_pane_copy_menu_item(
        &mut self,
        pane_id: mux::pane::PaneId,
        action: PaneCopyAction,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        let item_type = UIItemType::PaneCopyMenuItem {
            pane_id,
            action: action.clone(),
        };
        match event.kind {
            WMEK::Press(MousePress::Left) => {
                self.pressed_ui_item.replace(item_type);
                context.invalidate();
            }
            WMEK::Release(MousePress::Left) => {
                if self.pressed_ui_item.as_ref() == Some(&item_type) {
                    if let Some(pane) = Mux::get().get_pane(pane_id) {
                        self.perform_pane_copy(&pane, &action, CopySource::Button);
                    }
                    self.pane_copy_menu = None;
                    self.pressed_ui_item.take();
                    context.invalidate();
                }
            }
            _ => {}
        }
        context.set_cursor(Some(CursorIcon::Default));
    }

    pub fn mouse_event_close_tab(
        &mut self,
        idx: usize,
        source: CloseTabSource,
        item: &UIItem,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        let close_type = match source {
            CloseTabSource::TabBar => UIItemType::CloseTab(idx),
            CloseTabSource::Sidebar => UIItemType::SidebarCloseTab(idx),
        };
        match event.kind {
            WMEK::Press(MousePress::Left) => {
                self.pressed_ui_item.replace(close_type);
                context.invalidate();
            }
            WMEK::Release(MousePress::Left) => {
                if self.pressed_ui_item.as_ref() == Some(&close_type) {
                    log::debug!("Should close tab {}", idx);
                    self.close_specific_tab(idx, true);
                }
            }
            // The sidebar's close button belongs to its row: same menu as the
            // rest of the row.
            WMEK::Press(MousePress::Right) if source == CloseTabSource::Sidebar => {
                self.open_sidebar_context_menu(
                    SidebarContextMenuKind::Tab { tab_idx: idx },
                    &event,
                );
                context.invalidate();
            }
            WMEK::Press(MousePress::Right) => {
                if self.config.tab_close_context_menu {
                    self.close_tab_menu = Some(CloseTabMenuState {
                        x: item.x,
                        y: item.y + item.height,
                        source,
                        anchor_tab_idx: idx,
                    });
                    context.invalidate();
                }
            }
            _ => {}
        }
        context.set_cursor(Some(CursorIcon::Default));
    }

    pub fn mouse_event_close_tab_menu_item(
        &mut self,
        source: CloseTabSource,
        action: CloseTabMenuAction,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        let item_type = UIItemType::CloseTabMenuItem { source, action };
        match event.kind {
            WMEK::Press(MousePress::Left) => {
                self.pressed_ui_item.replace(item_type);
                context.invalidate();
            }
            WMEK::Release(MousePress::Left) => {
                if self.pressed_ui_item.as_ref() == Some(&item_type) {
                    let anchor_tab_idx = self
                        .close_tab_menu
                        .as_ref()
                        .map(|m| m.anchor_tab_idx)
                        .unwrap_or(0);
                    self.close_tab_menu = None;
                    match action {
                        CloseTabMenuAction::CloseAbove => self.close_tabs_above(anchor_tab_idx),
                        CloseTabMenuAction::CloseBelow => self.close_tabs_below(anchor_tab_idx),
                        CloseTabMenuAction::CloseAllOther => {
                            self.close_all_other_tabs(anchor_tab_idx)
                        }
                    }
                }
            }
            _ => {}
        }
        context.set_cursor(Some(CursorIcon::Default));
    }

    fn do_new_tab_button_click(&mut self, button: MousePress) {
        let pane = match self.get_active_pane_or_overlay() {
            Some(pane) => pane,
            None => return,
        };
        let action = match button {
            MousePress::Left => Some(KeyAssignment::SpawnTab(SpawnTabDomain::CurrentPaneDomain)),
            MousePress::Right => Some(KeyAssignment::ShowLauncher),
            MousePress::Middle => None,
        };

        async fn dispatch_new_tab_button(
            lua: Option<Rc<mlua::Lua>>,
            window: GuiWin,
            pane: MuxPane,
            button: MousePress,
            action: Option<KeyAssignment>,
        ) -> anyhow::Result<()> {
            let default_action = match lua {
                Some(lua) => {
                    let args = lua.pack_multi((
                        window.clone(),
                        pane,
                        format!("{button:?}"),
                        action.clone(),
                    ))?;
                    config::lua::emit_event(&lua, ("new-tab-button-click".to_string(), args))
                        .await
                        .map_err(|e| {
                            log::error!("while processing new-tab-button-click event: {:#}", e);
                            e
                        })?
                }
                None => true,
            };
            if let (true, Some(assignment)) = (default_action, action) {
                window.window.notify(TermWindowNotif::PerformAssignment {
                    pane_id: pane.0,
                    assignment,
                    tx: None,
                });
            }
            Ok(())
        }
        let window = GuiWin::new(self);
        let pane = MuxPane(pane.pane_id());
        promise::spawn::spawn(config::with_lua_config_on_main_thread(move |lua| {
            dispatch_new_tab_button(lua, window, pane, button, action)
        }))
        .detach();
    }

    pub fn mouse_event_tab_bar(
        &mut self,
        item: TabBarItem,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        match event.kind {
            WMEK::Press(MousePress::Left) => match item {
                TabBarItem::Tab { tab_idx, .. } => {
                    self.activate_tab(tab_idx as isize).ok();
                }
                TabBarItem::NewTabButton { .. } => {
                    self.do_new_tab_button_click(MousePress::Left);
                }
                TabBarItem::None | TabBarItem::LeftStatus | TabBarItem::RightStatus => {
                    let maximized = self
                        .window_state
                        .intersects(WindowState::MAXIMIZED | WindowState::FULL_SCREEN);
                    if let Some(ref window) = self.window {
                        if self.config.window_decorations
                            == WindowDecorations::INTEGRATED_BUTTONS | WindowDecorations::RESIZE
                        {
                            if self.last_mouse_click.as_ref().map(|c| c.streak) == Some(2) {
                                if maximized {
                                    window.restore();
                                } else {
                                    window.maximize();
                                }
                            }
                        }
                    }
                    // Potentially starting a drag by the tab bar
                    if !maximized {
                        self.window_drag_position.replace(event.clone());
                    }
                    context.request_drag_move();
                }
                TabBarItem::WindowButton(button) => {
                    use window::IntegratedTitleButton as Button;
                    if let Some(ref window) = self.window {
                        match button {
                            Button::Hide => window.hide(),
                            Button::Maximize => {
                                let maximized = self
                                    .window_state
                                    .intersects(WindowState::MAXIMIZED | WindowState::FULL_SCREEN);
                                if maximized {
                                    window.restore();
                                } else {
                                    window.maximize();
                                }
                            }
                            Button::Close => self.close_requested(&window.clone()),
                        }
                    }
                }
            },
            WMEK::Press(MousePress::Middle) => match item {
                TabBarItem::Tab { tab_idx, .. } => {
                    self.close_specific_tab(tab_idx, true);
                }
                TabBarItem::NewTabButton { .. } => {
                    self.do_new_tab_button_click(MousePress::Middle);
                }
                TabBarItem::None
                | TabBarItem::LeftStatus
                | TabBarItem::RightStatus
                | TabBarItem::WindowButton(_) => {}
            },
            WMEK::Press(MousePress::Right) => match item {
                TabBarItem::Tab { .. } => {
                    self.show_tab_navigator();
                }
                TabBarItem::NewTabButton { .. } => {
                    self.do_new_tab_button_click(MousePress::Right);
                }
                TabBarItem::None
                | TabBarItem::LeftStatus
                | TabBarItem::RightStatus
                | TabBarItem::WindowButton(_) => {}
            },
            WMEK::Move => match item {
                TabBarItem::None | TabBarItem::LeftStatus | TabBarItem::RightStatus => {
                    context.set_window_drag_position(event.screen_coords);
                }
                TabBarItem::WindowButton(window::IntegratedTitleButton::Maximize) => {
                    let item = self.last_ui_item.clone().unwrap();
                    let bounds: ::window::ScreenRect = euclid::rect(
                        item.x as isize - (event.coords.x as isize - event.screen_coords.x),
                        item.y as isize - (event.coords.y as isize - event.screen_coords.y),
                        item.width as isize,
                        item.height as isize,
                    );
                    context.set_maximize_button_position(bounds);
                }
                TabBarItem::WindowButton(_)
                | TabBarItem::Tab { .. }
                | TabBarItem::NewTabButton { .. } => {}
            },
            WMEK::VertScrollLines(n) => {
                if self.config.mouse_wheel_scrolls_tabs {
                    self.activate_tab_relative(if n < 1 { 1 } else { -1 }, true)
                        .ok();
                }
            }
            _ => {}
        }
        context.set_cursor(Some(CursorIcon::Default));
    }

    pub fn mouse_event_above_scroll_thumb(
        &mut self,
        _item: UIItem,
        pane: Arc<dyn Pane>,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        if let WMEK::Press(MousePress::Left) = event.kind {
            let dims = pane.get_dimensions();
            let current_viewport = self.get_viewport(pane.pane_id());
            // Page up
            self.set_viewport(
                pane.pane_id(),
                Some(
                    current_viewport
                        .unwrap_or(dims.physical_top)
                        .saturating_sub(self.terminal_size.rows.try_into().unwrap()),
                ),
                dims,
            );
        }
        context.set_cursor(Some(CursorIcon::Default));
    }

    pub fn mouse_event_below_scroll_thumb(
        &mut self,
        _item: UIItem,
        pane: Arc<dyn Pane>,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        if let WMEK::Press(MousePress::Left) = event.kind {
            let dims = pane.get_dimensions();
            let current_viewport = self.get_viewport(pane.pane_id());
            // Page down
            self.set_viewport(
                pane.pane_id(),
                Some(
                    current_viewport
                        .unwrap_or(dims.physical_top)
                        .saturating_add(self.terminal_size.rows.try_into().unwrap()),
                ),
                dims,
            );
        }
        context.set_cursor(Some(CursorIcon::Default));
    }

    pub fn mouse_event_scroll_thumb(
        &mut self,
        item: UIItem,
        _pane: Arc<dyn Pane>,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        if let WMEK::Press(MousePress::Left) = event.kind {
            // Start a scroll drag
            // self.scroll_drag_start = Some(from_top);
            self.dragging = Some((item, event));
        }
        context.set_cursor(Some(CursorIcon::Default));
    }

    pub fn mouse_event_split(
        &mut self,
        item: UIItem,
        split: PositionedSplit,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        context.set_cursor(Some(match &split.direction {
            SplitDirection::Horizontal => CursorIcon::EwResize,
            SplitDirection::Vertical => CursorIcon::NsResize,
        }));

        if event.kind == WMEK::Press(MousePress::Left) {
            self.dragging.replace((item, event));
        }
    }

    fn mouse_event_terminal(
        &mut self,
        mut pane: Arc<dyn Pane>,
        position: ClickPosition,
        event: MouseEvent,
        context: &dyn WindowOps,
        capture_mouse: bool,
    ) {
        let mut is_click_to_focus_pane = false;

        let ClickPosition {
            mut column,
            mut row,
            mut x_pixel_offset,
            mut y_pixel_offset,
        } = position;

        let is_already_captured = matches!(
            self.current_mouse_capture,
            Some(MouseCapture::TerminalPane(_))
        );

        for pos in self.get_panes_to_render() {
            if !is_already_captured
                && row >= pos.top as i64
                && row <= (pos.top + pos.height) as i64
                && column >= pos.left
                && column <= pos.left + pos.width
            {
                if pane.pane_id() != pos.pane.pane_id() {
                    // We're over a pane that isn't active
                    match &event.kind {
                        WMEK::Press(_) => {
                            let mux = Mux::get();
                            mux.get_active_tab_for_window(self.mux_window_id)
                                .map(|tab| tab.set_active_idx(pos.index));

                            pane = Arc::clone(&pos.pane);
                            is_click_to_focus_pane = true;
                        }
                        WMEK::Move => {
                            if self.config.pane_focus_follows_mouse {
                                let mux = Mux::get();
                                mux.get_active_tab_for_window(self.mux_window_id)
                                    .map(|tab| tab.set_active_idx(pos.index));

                                pane = Arc::clone(&pos.pane);
                                context.invalidate();
                            }
                        }
                        WMEK::Release(_) | WMEK::HorzScrollCols(_) => {}
                        WMEK::VertScrollLines(_) => {
                            // Let wheel events route to the hovered pane,
                            // even if it doesn't have focus
                            pane = Arc::clone(&pos.pane);
                            context.invalidate();
                        }
                    }
                }
                column = column.saturating_sub(pos.left);
                row = row.saturating_sub(pos.top as i64);
                break;
            } else if is_already_captured && pane.pane_id() == pos.pane.pane_id() {
                column = column.saturating_sub(pos.left);
                row = row.saturating_sub(pos.top as i64).max(0);

                if position.column < pos.left {
                    x_pixel_offset -= self.render_metrics.cell_size.width
                        * (pos.left as isize - position.column as isize);
                }
                if position.row < pos.top as i64 {
                    y_pixel_offset -= self.render_metrics.cell_size.height
                        * (pos.top as isize - position.row as isize);
                }

                break;
            }
        }

        if capture_mouse {
            self.current_mouse_capture = Some(MouseCapture::TerminalPane(pane.pane_id()));
        }

        let is_focused = if let Some(focused) = self.focused.as_ref() {
            !self.config.swallow_mouse_click_on_window_focus
                || (focused.elapsed() > Duration::from_millis(200))
        } else {
            false
        };

        if self.focused.is_some() && !is_focused {
            if matches!(&event.kind, WMEK::Press(_))
                && self.config.swallow_mouse_click_on_window_focus
            {
                // Entering click to focus state
                self.is_click_to_focus_window = true;
                context.invalidate();
                log::trace!("enter click to focus");
                return;
            }
        }
        if self.is_click_to_focus_window && matches!(&event.kind, WMEK::Release(_)) {
            // Exiting click to focus state
            self.is_click_to_focus_window = false;
            context.invalidate();
            log::trace!("exit click to focus");
            return;
        }

        let allow_action = if self.is_click_to_focus_window || !is_focused {
            matches!(
                &event.kind,
                WMEK::VertScrollLines(_) | WMEK::HorzScrollCols(_)
            )
        } else {
            true
        };

        log::trace!(
            "is_focused={} allow_action={} event={:?}",
            is_focused,
            allow_action,
            event
        );

        // Rows beside a raised Changes panel were wrapped on screen: map the
        // screen cell back to the cell the program wrote.
        if let Some((wrapped_row, wrapped_column)) =
            self.diff_panel_wrap_hit(pane.pane_id(), row, column)
        {
            row = wrapped_row.max(0);
            column = wrapped_column;
        }

        let dims = pane.get_dimensions();
        let stable_row = self
            .get_viewport(pane.pane_id())
            .unwrap_or(dims.physical_top)
            + row as StableRowIndex;

        self.pane_state(pane.pane_id())
            .mouse_terminal_coords
            .replace((
                ClickPosition {
                    column,
                    row,
                    x_pixel_offset,
                    y_pixel_offset,
                },
                stable_row,
            ));

        pane.apply_hyperlinks(stable_row..stable_row + 1, &self.config.hyperlink_rules);

        struct FindCurrentLink {
            current: Option<Arc<Hyperlink>>,
            stable_row: StableRowIndex,
            column: usize,
        }

        impl WithPaneLines for FindCurrentLink {
            fn with_lines_mut(&mut self, stable_top: StableRowIndex, lines: &mut [&mut Line]) {
                if stable_top == self.stable_row {
                    if let Some(line) = lines.get(0) {
                        if let Some(cell) = line.get_cell(self.column) {
                            self.current = cell.attrs().hyperlink().cloned();
                        }
                    }
                }
            }
        }

        let mut find_link = FindCurrentLink {
            current: None,
            stable_row,
            column,
        };
        pane.with_lines_mut(stable_row..stable_row + 1, &mut find_link);
        let new_highlight = find_link.current;

        match (self.current_highlight.as_ref(), new_highlight) {
            (Some(old_link), Some(new_link)) if Arc::ptr_eq(&old_link, &new_link) => {
                // Unchanged
            }
            (None, None) => {
                // Unchanged
            }
            (_, rhs) => {
                // We're hovering over a different URL, so invalidate and repaint
                // so that we render the underline correctly
                self.current_highlight = rhs;
                context.invalidate();
            }
        };

        if self.update_secret_reveal(pane.pane_id(), stable_row, column) {
            context.invalidate();
        }

        let outside_window = event.coords.x < 0
            || event.coords.x as usize > self.dimensions.pixel_width
            || event.coords.y < 0
            || event.coords.y as usize > self.dimensions.pixel_height;

        context.set_cursor(Some(if self.current_highlight.is_some() {
            // When hovering over a hyperlink, show an appropriate
            // mouse cursor to give the cue that it is clickable
            CursorIcon::Pointer
        } else if pane.is_mouse_grabbed() || outside_window {
            CursorIcon::Default
        } else {
            CursorIcon::Text
        }));

        let event_trigger_type = match &event.kind {
            WMEK::Press(press) => {
                let press = mouse_press_to_tmb(press);
                match self.last_mouse_click.as_ref() {
                    Some(LastMouseClick { streak, button, .. }) if *button == press => {
                        Some(MouseEventTrigger::Down {
                            streak: *streak,
                            button: press,
                        })
                    }
                    _ => None,
                }
            }
            WMEK::Release(press) => {
                let press = mouse_press_to_tmb(press);
                match self.last_mouse_click.as_ref() {
                    Some(LastMouseClick { streak, button, .. }) if *button == press => {
                        Some(MouseEventTrigger::Up {
                            streak: *streak,
                            button: press,
                        })
                    }
                    _ => None,
                }
            }
            WMEK::Move => {
                if !self.current_mouse_buttons.is_empty() {
                    if let Some(LastMouseClick { streak, button, .. }) =
                        self.last_mouse_click.as_ref()
                    {
                        if Some(*button)
                            == self.current_mouse_buttons.last().map(mouse_press_to_tmb)
                        {
                            Some(MouseEventTrigger::Drag {
                                streak: *streak,
                                button: *button,
                            })
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                } else {
                    None
                }
            }
            WMEK::VertScrollLines(amount) => Some(match *amount {
                0 => return,
                1.. => MouseEventTrigger::Down {
                    streak: 1,
                    button: MouseButton::WheelUp(amount.unsigned_abs() as usize),
                },
                // Wheel buttons take a magnitude; the sign only picks the direction.
                _ => MouseEventTrigger::Down {
                    streak: 1,
                    button: MouseButton::WheelDown(amount.unsigned_abs() as usize),
                },
            }),
            WMEK::HorzScrollCols(amount) => Some(match *amount {
                0 => return,
                1.. => MouseEventTrigger::Down {
                    streak: 1,
                    button: MouseButton::WheelLeft(amount.unsigned_abs() as usize),
                },
                // Wheel buttons take a magnitude; the sign only picks the direction.
                _ => MouseEventTrigger::Down {
                    streak: 1,
                    button: MouseButton::WheelRight(amount.unsigned_abs() as usize),
                },
            }),
        };

        if allow_action {
            if let Some(mut event_trigger_type) = event_trigger_type {
                self.current_event = Some(event_trigger_type.to_dynamic());
                let mut modifiers = event.modifiers;

                // A program that died on the alternate screen leaves the shell
                // prompt there, and the wheel walks shell history instead of
                // scrolling. Switch back first so everything below -- mouse
                // reporting, the alt-screen binding filter -- sees the primary
                // screen and the wheel scrolls the scrollback.
                if matches!(
                    event.kind,
                    WMEK::VertScrollLines(_) | WMEK::HorzScrollCols(_)
                ) && self.config.heal_stranded_alt_screen
                    && pane.alt_screen_is_stranded()
                {
                    log::info!(
                        "pane {}: shell prompt on the alternate screen; leaving it",
                        pane.pane_id()
                    );
                    pane.perform_actions(
                        crate::termwindow::tgz_alt_screen::leave_alt_screen_actions(),
                    );
                }

                // Since we use shift to force assessing the mouse bindings, pretend
                // that shift is not one of the mods when the mouse is grabbed.
                let mut mouse_reporting = pane.is_mouse_grabbed();
                if mouse_reporting {
                    if modifiers.contains(self.config.bypass_mouse_reporting_modifiers) {
                        modifiers.remove(self.config.bypass_mouse_reporting_modifiers);
                        mouse_reporting = false;
                    }
                }

                if mouse_reporting {
                    // If they were scrolled back prior to launching an
                    // application that captures the mouse, then mouse based
                    // scrolling assignments won't have any effect.
                    // Ensure that we scroll to the bottom if they try to
                    // use the mouse so that things are less surprising
                    self.scroll_to_bottom(&pane);
                }

                // normalize delta and streak to make mouse assignment
                // easier to wrangle
                match event_trigger_type {
                    MouseEventTrigger::Down {
                        ref mut streak,
                        button:
                            MouseButton::WheelUp(ref mut delta)
                            | MouseButton::WheelDown(ref mut delta)
                            | MouseButton::WheelLeft(ref mut delta)
                            | MouseButton::WheelRight(ref mut delta),
                    }
                    | MouseEventTrigger::Up {
                        ref mut streak,
                        button:
                            MouseButton::WheelUp(ref mut delta)
                            | MouseButton::WheelDown(ref mut delta)
                            | MouseButton::WheelLeft(ref mut delta)
                            | MouseButton::WheelRight(ref mut delta),
                    }
                    | MouseEventTrigger::Drag {
                        ref mut streak,
                        button:
                            MouseButton::WheelUp(ref mut delta)
                            | MouseButton::WheelDown(ref mut delta)
                            | MouseButton::WheelLeft(ref mut delta)
                            | MouseButton::WheelRight(ref mut delta),
                    } => {
                        *streak = 1;
                        *delta = 1;
                    }
                    _ => {}
                };

                let mouse_mods = config::MouseEventTriggerMods {
                    mods: modifiers,
                    mouse_reporting,
                    alt_screen: if pane.is_alt_screen_active() {
                        MouseEventAltScreen::True
                    } else {
                        MouseEventAltScreen::False
                    },
                };

                if let Some(action) = self.input_map.lookup_mouse(event_trigger_type, mouse_mods) {
                    self.perform_key_assignment(&pane, &action).ok();
                    return;
                }
            }
        }

        let mouse_event = wezterm_term::MouseEvent {
            kind: match event.kind {
                WMEK::Move => TMEK::Move,
                WMEK::VertScrollLines(_) | WMEK::HorzScrollCols(_) | WMEK::Press(_) => TMEK::Press,
                WMEK::Release(_) => TMEK::Release,
            },
            button: match event.kind {
                WMEK::Release(ref press) | WMEK::Press(ref press) => mouse_press_to_tmb(press),
                WMEK::Move => {
                    if event.mouse_buttons == WMB::LEFT {
                        TMB::Left
                    } else if event.mouse_buttons == WMB::RIGHT {
                        TMB::Right
                    } else if event.mouse_buttons == WMB::MIDDLE {
                        TMB::Middle
                    } else {
                        TMB::None
                    }
                }
                WMEK::VertScrollLines(amount) => {
                    if amount > 0 {
                        TMB::WheelUp(amount.unsigned_abs() as usize)
                    } else {
                        TMB::WheelDown(amount.unsigned_abs() as usize)
                    }
                }
                WMEK::HorzScrollCols(amount) => {
                    if amount > 0 {
                        TMB::WheelLeft(amount.unsigned_abs() as usize)
                    } else {
                        TMB::WheelRight(amount.unsigned_abs() as usize)
                    }
                }
            },
            x: column,
            y: row,
            x_pixel_offset,
            y_pixel_offset,
            modifiers: event.modifiers,
        };

        if allow_action
            && !(self.config.swallow_mouse_click_on_pane_focus && is_click_to_focus_pane)
        {
            pane.mouse_event(mouse_event).ok();
        }

        match event.kind {
            WMEK::Move => {}
            _ => {
                context.invalidate();
            }
        }
    }

    fn mouse_event_sidebar_agent_section_header(
        &mut self,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        // Right-click offers the section's options; it never changes one
        // itself.
        if event.kind == WMEK::Press(MousePress::Right) {
            self.open_sidebar_context_menu(SidebarContextMenuKind::AgentSection, &event);
            context.invalidate();
            return;
        }
        if event.kind == WMEK::Release(MousePress::Left) {
            self.toggle_agent_section_collapsed();
            context.invalidate();
        }
    }

    fn toggle_agent_section_collapsed(&mut self) {
        let collapsed = {
            let mut state = self.agent_herd_state.borrow_mut();
            state.collapsed = !state.collapsed;
            state.collapsed
        };
        crate::termwindow::tgz_ui_state::save_agent_section_collapsed(collapsed);
    }

    pub(crate) fn toggle_agent_herd_view(&mut self) {
        let view = {
            let mut state = self.agent_herd_state.borrow_mut();
            state.view = state.view.toggled();
            state.view
        };
        crate::termwindow::tgz_ui_state::save_agent_section_view(view);
    }

    /// Open the context menu for `kind` at the pointer.
    fn open_sidebar_context_menu(&mut self, kind: SidebarContextMenuKind, event: &MouseEvent) {
        self.sidebar_context_menu = Some(SidebarContextMenuState {
            x: event.coords.x.max(0) as usize,
            y: event.coords.y.max(0) as usize,
            kind,
        });
    }

    fn mouse_event_sidebar_context_menu_item(
        &mut self,
        action: SidebarContextAction,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        context.set_cursor(Some(CursorIcon::Default));
        if event.kind != WMEK::Release(MousePress::Left) {
            return;
        }
        context.invalidate();
        // A row of the new-tab menu rather than of a context menu.
        if action == SidebarContextAction::ShowLauncher {
            self.new_tab_menu = None;
            self.do_new_tab_button_click(MousePress::Right);
            return;
        }
        if action == SidebarContextAction::ShowPaneLayouts {
            self.new_tab_menu = None;
            self.show_pane_layout_menu();
            return;
        }
        // From the new-tab menu or the Layouts menu, it does the same.
        if let SidebarContextAction::OpenUserPaneLayout(idx) = action {
            self.new_tab_menu = None;
            self.sidebar_context_menu = None;
            if let Some(name) = self.config.tgz_layouts.get(idx).map(|def| def.name.clone()) {
                self.open_user_pane_layout(&name);
            }
            return;
        }
        let Some(menu) = self.sidebar_context_menu.take() else {
            return;
        };
        match (menu.kind, action) {
            (SidebarContextMenuKind::Tab { tab_idx }, SidebarContextAction::CopyMenu) => {
                self.toggle_sidebar_tab_copy_menu(tab_idx, menu.x, menu.y);
            }
            (SidebarContextMenuKind::Tab { .. }, SidebarContextAction::TabNavigator) => {
                self.show_tab_navigator();
            }
            (SidebarContextMenuKind::Tab { tab_idx }, SidebarContextAction::CloseTab) => {
                self.close_specific_tab(tab_idx, true);
            }
            (SidebarContextMenuKind::Tab { tab_idx }, SidebarContextAction::RemoveWorktree) => {
                self.remove_tab_worktree(tab_idx);
            }
            (SidebarContextMenuKind::Tab { .. }, SidebarContextAction::OpenPort(port)) => {
                let _ = open_url(&format!("http://localhost:{port}"));
            }
            (SidebarContextMenuKind::Tab { tab_idx }, SidebarContextAction::OpenPullRequest) => {
                if let Some(pr) = self.tab_ports_and_pr(tab_idx).1 {
                    let _ = open_url(&pr.url);
                }
            }
            (SidebarContextMenuKind::Tab { tab_idx }, SidebarContextAction::CloseTabsAbove) => {
                self.close_tabs_above(tab_idx);
            }
            (SidebarContextMenuKind::Tab { tab_idx }, SidebarContextAction::CloseTabsBelow) => {
                self.close_tabs_below(tab_idx);
            }
            (SidebarContextMenuKind::Tab { tab_idx }, SidebarContextAction::CloseOtherTabs) => {
                self.close_all_other_tabs(tab_idx);
            }
            (SidebarContextMenuKind::AgentSection, SidebarContextAction::ToggleHerdView) => {
                self.toggle_agent_herd_view();
            }
            (
                SidebarContextMenuKind::AgentSection,
                SidebarContextAction::ToggleAgentSectionCollapsed,
            ) => {
                self.toggle_agent_section_collapsed();
            }
            (SidebarContextMenuKind::Tab { tab_idx }, SidebarContextAction::TabColor) => {
                if let Some(tab) = self.mux_tab_ids().get(tab_idx).copied() {
                    self.open_sidebar_swatch(menu.x, menu.y, super::SwatchTarget::TabBg(tab));
                }
            }
            (SidebarContextMenuKind::Tab { tab_idx }, SidebarContextAction::TabTextColor) => {
                if let Some(tab) = self.mux_tab_ids().get(tab_idx).copied() {
                    self.open_sidebar_swatch(menu.x, menu.y, super::SwatchTarget::TabFg(tab));
                }
            }
            (SidebarContextMenuKind::Tab { tab_idx }, SidebarContextAction::MoveToGroupMenu) => {
                self.sidebar_context_menu = Some(SidebarContextMenuState {
                    x: menu.x,
                    y: menu.y,
                    kind: SidebarContextMenuKind::MoveToGroup { tab_idx },
                });
            }
            (
                SidebarContextMenuKind::MoveToGroup { tab_idx },
                SidebarContextAction::MoveToGroup(group_idx),
            ) => {
                if let Some(tab) = self.mux_tab_ids().get(tab_idx).copied() {
                    let mut groups = self.tab_groups.borrow_mut();
                    if let Some(id) = groups.groups().get(group_idx).map(|g| g.id.clone()) {
                        groups.move_tab(tab, &id);
                    }
                }
            }
            (SidebarContextMenuKind::MoveToGroup { tab_idx }, SidebarContextAction::NewGroup) => {
                self.sidebar_search = None;
                self.tab_group_edit = Some(super::TabGroupEdit {
                    text: String::new(),
                    target: super::TabGroupEditTarget::New {
                        tab: self.mux_tab_ids().get(tab_idx).copied(),
                    },
                });
            }
            (
                SidebarContextMenuKind::Group { .. } | SidebarContextMenuKind::Sidebar,
                SidebarContextAction::NewGroup,
            ) => {
                self.sidebar_search = None;
                self.tab_group_edit = Some(super::TabGroupEdit {
                    text: String::new(),
                    target: super::TabGroupEditTarget::New { tab: None },
                });
            }
            (SidebarContextMenuKind::Group { group_idx }, action) => {
                let id = self
                    .tab_groups
                    .borrow()
                    .groups()
                    .get(group_idx)
                    .map(|group| group.id.clone());
                let Some(id) = id else {
                    return;
                };
                match (action, &id) {
                    (SidebarContextAction::RenameGroup, _) => {
                        let text = self.tab_groups.borrow().display_name(&id);
                        self.sidebar_search = None;
                        self.tab_group_edit = Some(super::TabGroupEdit {
                            text,
                            target: super::TabGroupEditTarget::Rename(id.clone()),
                        });
                    }
                    (SidebarContextAction::GroupColor, _) => {
                        self.open_sidebar_swatch(
                            menu.x,
                            menu.y,
                            super::SwatchTarget::Group(id.clone()),
                        );
                    }
                    (SidebarContextAction::DeleteGroup, _) => {
                        self.delete_tab_group(id.clone(), false);
                    }
                    (SidebarContextAction::DeleteGroupWithTabs, _) => {
                        self.delete_tab_group(id.clone(), true);
                    }
                    (SidebarContextAction::RegroupByFolder, _) => {
                        self.tab_groups.borrow_mut().regroup_by_folder();
                    }
                    (SidebarContextAction::CloseGroupTabs, _) => {
                        let ids = self.mux_tab_ids();
                        let tabs = self.tab_groups.borrow().tabs_of(&id, &ids);
                        let anchor = tabs
                            .first()
                            .and_then(|tab| ids.iter().position(|id| id == tab))
                            .unwrap_or(0);
                        self.close_tabs_confirming(tabs, anchor);
                    }
                    _ => {}
                }
            }
            (SidebarContextMenuKind::PaneLayouts, SidebarContextAction::BalancePanes) => {
                self.balance_panes();
            }
            (
                SidebarContextMenuKind::PaneLayouts,
                SidebarContextAction::ApplyPaneLayout(layout),
            ) => {
                self.apply_pane_layout(layout);
            }
            (SidebarContextMenuKind::Sidebar, SidebarContextAction::CustomizeFooter) => {
                self.start_sidebar_footer_edit();
            }
            (SidebarContextMenuKind::Sidebar, SidebarContextAction::ShowSettings) => {
                self.show_settings();
            }
            (SidebarContextMenuKind::FooterAdd, SidebarContextAction::AddFooterItem(added)) => {
                use crate::termwindow::tgz_footer;
                let (rows, _) = self.sidebar_footer_full_rows();
                let next = tgz_footer::footer_add(&rows, added, self.sidebar_footer_max_per_row());
                tgz_footer::settle_weight(&mut self.sidebar_footer_weights, &next, added);
                self.sidebar_footer_custom = Some(next);
            }
            (SidebarContextMenuKind::FooterAdd, SidebarContextAction::NewCustomButton) => {
                self.finish_sidebar_footer_edit();
                self.show_settings_section(
                    crate::termwindow::tgz_settings::catalog::Section::Buttons,
                );
            }
            (
                SidebarContextMenuKind::FooterItem(removed),
                SidebarContextAction::RemoveFooterItem,
            ) => {
                use crate::termwindow::tgz_footer;
                let (rows, _) = self.sidebar_footer_full_rows();
                self.sidebar_footer_custom = Some(tgz_footer::footer_remove(&rows, removed));
                self.sidebar_footer_weights.remove(&removed);
            }
            // A row that does not belong to the menu it was painted in.
            _ => {}
        }
    }

    /// Scroll the agent list when it is taller than the section. Wheel notches
    /// move one row; the per-frame `visible_rows` and `agents.len()` bound it.
    fn mouse_event_sidebar_agent_section_wheel(
        &mut self,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        let amount = match event.kind {
            WMEK::VertScrollLines(n) => n,
            WMEK::HorzScrollCols(n) => n,
            _ => return,
        };
        // `amount` is the lines-per-notch the OS reported; sign is wheel
        // direction. Delta in rows = the notch count, one row per notch.
        let delta = if amount > 0 { 1 } else { -1 };
        let clamped = {
            let state = self.agent_herd_state.borrow();
            let max = state.agents.len().saturating_sub(state.visible_rows);
            state.scroll_offset.saturating_add_signed(delta).min(max)
        };
        let changed = {
            let mut state = self.agent_herd_state.borrow_mut();
            let changed = state.scroll_offset != clamped;
            state.scroll_offset = clamped;
            changed
        };
        if changed {
            context.invalidate();
        }
    }

    /// Clicking a row brings that agent on screen. Expanding is the chevron's
    /// job — the row used to only toggle its own detail, which meant there was
    /// no way to reach the agent from the sidebar at all.
    fn mouse_event_sidebar_agent_row(
        &mut self,
        key: &AgentKey,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        // Right-click opens/closes this row's action menu, on press like every
        // other context menu.
        if event.kind == WMEK::Press(MousePress::Right) {
            let mut state = self.agent_herd_state.borrow_mut();
            state.context_menu = if state.context_menu.as_ref() == Some(key) {
                None
            } else {
                Some(key.clone())
            };
            context.invalidate();
            return;
        }
        // A row is selected on press, as a tab row is.
        if event.kind != WMEK::Press(MousePress::Left) {
            return;
        }
        // A left click anywhere while a row menu is open closes it (the menu's
        // own actions are separate UIItems that win the hit-test).
        self.agent_herd_state.borrow_mut().context_menu = None;
        match self.herd_agent_by_key(key) {
            Some(agent) if !agent.is_detached() => {
                self.focus_herd_agent(&agent);
            }
            // Detached: there is no pane to show. Say so in the section header
            // (deduped by the 5s feedback window) instead of an OS toast on
            // every click, and expand so the Resume button is visible.
            Some(_) => {
                self.toggle_herd_row_expansion(key);
                self.agent_herd_state.borrow_mut().feedback = Some((
                    "not attached here — use Resume".to_string(),
                    std::time::Instant::now(),
                ));
            }
            None => {}
        }
        context.invalidate();
    }

    fn mouse_event_sidebar_agent_row_chevron(
        &mut self,
        key: &AgentKey,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        if event.kind == WMEK::Release(MousePress::Left) {
            self.pressed_ui_item = None;
            self.toggle_herd_row_expansion(key);
            context.invalidate();
        }
    }

    pub(crate) fn toggle_herd_row_expansion(&mut self, key: &AgentKey) {
        let mut state = self.agent_herd_state.borrow_mut();
        state.expanded = if state.expanded.as_ref() == Some(key) {
            None
        } else {
            Some(key.clone())
        };
        let expanded_now = state.expanded.is_some();
        drop(state);
        // An expanded row is taller than a plain one; keep it on screen.
        if expanded_now {
            self.scroll_agent_selection_into_view(key);
        }
    }

    /// Look up a row by identity: the list is rebuilt every paint, so the
    /// agent that was under the cursor may have moved by now.
    pub(crate) fn herd_agent_by_key(&self, key: &AgentKey) -> Option<crate::agent_herd::HerdAgent> {
        self.agent_herd_state
            .borrow()
            .agents
            .iter()
            .find(|agent| &agent.key() == key)
            .cloned()
    }

    pub(crate) fn focus_herd_agent(&mut self, agent: &crate::agent_herd::HerdAgent) {
        let Some(pane_id) = agent.pane_id else {
            self.set_agent_feedback("Agent pane not found");
            return;
        };
        // The sidebar path also activates the containing tab and refreshes the
        // title; fall back to the mux for a pane in another window.
        if self.activate_sidebar_pane(pane_id) {
            return;
        }
        if let Err(err) = Mux::get().focus_pane_and_containing_tab(pane_id) {
            self.set_agent_feedback(format!("Could not focus agent: {err}"));
            log::warn!("could not focus agent pane {pane_id}: {err:#}");
        }
    }

    fn mouse_event_sidebar_agent_action(
        &mut self,
        key: &AgentKey,
        action: AgentRowAction,
        event: MouseEvent,
        context: &dyn WindowOps,
    ) {
        if event.kind != WMEK::Release(MousePress::Left) {
            return;
        }
        self.pressed_ui_item = None;
        let Some(agent) = self.herd_agent_by_key(key) else {
            return;
        };

        match action {
            AgentRowAction::Log => self.show_agent_log(agent.clone()),
            AgentRowAction::CopyId => {
                if let Some(id) = agent.session_id.as_deref() {
                    self.copy_to_clipboard(ClipboardCopyDestination::Clipboard, id.to_string());
                    self.agent_herd_state.borrow_mut().feedback =
                        Some(("session id copied".to_string(), Instant::now()));
                }
            }
            AgentRowAction::Transcript => {
                match crate::agent_herd::transcript_source_for(
                    &agent.provider,
                    agent.session_id.as_deref(),
                    agent.cwd.as_deref(),
                    agent.home.as_deref(),
                ) {
                    // OpenCode keeps every session in one opencode.db with no
                    // per-session file; the Log overlay reads it live instead.
                    crate::agent_herd::TranscriptSource::Live => self.show_agent_log(agent.clone()),
                    // A vendor with a real per-session transcript file: reveal it.
                    crate::agent_herd::TranscriptSource::File(path) => {
                        let _ = open_url(&format!("file://{}", path.display()));
                    }
                    // Claude reports "not found" only once it had enough to
                    // look (a session id and a cwd) and still came up empty;
                    // missing identity for Claude silently does nothing, same
                    // as before. Every other vendor with no transcript falls
                    // back to the working directory.
                    crate::agent_herd::TranscriptSource::None => {
                        if agent.provider == "claude" {
                            if agent.cwd.is_some() && agent.session_id.is_some() {
                                self.set_agent_feedback("Transcript not found");
                            }
                        } else if let Some(cwd) = agent.cwd.as_ref() {
                            let _ = open_url(&format!("file://{}", cwd.display()));
                        }
                    }
                }
            }
            AgentRowAction::Focus => self.focus_herd_agent(&agent),
            AgentRowAction::Resume => {
                let session_id = agent.session_id.clone().unwrap_or_default();
                let cwd = agent.cwd.clone();
                match (session_id.is_empty(), cwd) {
                    (false, Some(cwd)) => {
                        // Capture the highest pane id in existence now, so the
                        // bind we record targets only the pane the resume spawns
                        // (OpenCode reports no cwd, so the cwd bind can't fire).
                        let floor = Mux::get()
                            .iter_panes()
                            .iter()
                            .map(|p| p.pane_id())
                            .max()
                            .unwrap_or(0) as u64;
                        self.agent_resume_binds.borrow_mut().push((
                            session_id.clone(),
                            agent.provider.clone(),
                            floor,
                            Instant::now() + Duration::from_secs(30),
                        ));
                        self.resume_agent_session_by_id(
                            &agent.provider,
                            &session_id,
                            cwd,
                            Some(&agent.name),
                            &agent.origin,
                            None,
                        );
                        // Force a re-scan so the new pane binds to the agent
                        // and the Resume button flips to Focus. Invalidating
                        // the cache is what does that; setting the in-flight
                        // marker instead -- which is what this used to do --
                        // suppressed `kick_agent_herd_scan` on every later
                        // frame, freezing every filesystem-derived status,
                        // including `Working`, for the life of the window.
                        self.agent_herd_session_cache = None;
                    }
                    // Without both an id and a directory the resume command
                    // cannot be built; saying so beats spawning something wrong.
                    _ => {
                        crate::termwindow::tgz_notify::status(
                            wezterm_toast_notification::ToastNotification {
                                title: "Agent resume".to_string(),
                                message: "This agent did not report a session id and directory"
                                    .to_string(),
                                url: None,
                                timeout: Some(std::time::Duration::from_millis(2600)),
                            },
                        );
                    }
                }
            }
            AgentRowAction::Attach | AgentRowAction::Logs | AgentRowAction::Stop => {
                let Some(pane) = agent.pane_id.and_then(|id| Mux::get().get_pane(id)) else {
                    crate::termwindow::tgz_notify::status(
                        wezterm_toast_notification::ToastNotification {
                            title: "Agent".to_string(),
                            message: format!(
                                "{} needs a live pane; this agent is detached",
                                action.label()
                            ),
                            url: None,
                            timeout: Some(std::time::Duration::from_millis(2600)),
                        },
                    );
                    return;
                };
                match action {
                    AgentRowAction::Attach => self.agent_attach_pane(&pane),
                    AgentRowAction::Logs => self.agent_open_logs_for_pane(&pane),
                    AgentRowAction::Stop => {
                        if let Err(err) = pane.key_down(KeyCode::Char('c'), KeyModifiers::CTRL) {
                            log::warn!("failed to send agent interrupt: {err:#}");
                        } else {
                            // The same word the toolbelt's Stop gives, so the
                            // click is seen to have done something.
                            crate::termwindow::tgz_notify::status(
                                wezterm_toast_notification::ToastNotification {
                                    title: "Agent control".to_string(),
                                    message: "Sent Ctrl-C to the agent pane".to_string(),
                                    url: None,
                                    timeout: Some(Duration::from_millis(1800)),
                                },
                            );
                        }
                    }
                    _ => unreachable!("outer match limits this to attach/logs/stop"),
                }
            }
        }
        self.agent_herd_state.borrow_mut().context_menu = None;
        context.invalidate();
    }
}

fn mouse_press_to_tmb(press: &MousePress) -> TMB {
    match press {
        MousePress::Left => TMB::Left,
        MousePress::Right => TMB::Right,
        MousePress::Middle => TMB::Middle,
    }
}

/// What an arrow key does to the selection in an open menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DropdownKeyStep {
    Select(usize),
    /// Already on the first or last visible row: scroll, if there is more.
    PastEdge,
    Nothing,
}

/// Move the selection among `len` visible rows by `delta` (-1 up, 1 down).
/// With nothing selected, down starts at the first row and up at the last.
pub(crate) fn dropdown_key_step(
    len: usize,
    current: Option<usize>,
    delta: isize,
) -> DropdownKeyStep {
    if len == 0 {
        return DropdownKeyStep::Nothing;
    }
    match current {
        None if delta > 0 => DropdownKeyStep::Select(0),
        None => DropdownKeyStep::Select(len - 1),
        Some(idx) if delta > 0 && idx + 1 < len => DropdownKeyStep::Select(idx + 1),
        Some(idx) if delta < 0 && idx > 0 => DropdownKeyStep::Select(idx - 1),
        Some(_) => DropdownKeyStep::PastEdge,
    }
}

#[cfg(test)]
mod dropdown_key_tests {
    use super::*;

    #[test]
    fn arrows_walk_the_rows_and_stop_at_the_edges() {
        assert_eq!(dropdown_key_step(0, None, 1), DropdownKeyStep::Nothing);
        assert_eq!(dropdown_key_step(3, None, 1), DropdownKeyStep::Select(0));
        assert_eq!(dropdown_key_step(3, None, -1), DropdownKeyStep::Select(2));
        assert_eq!(dropdown_key_step(3, Some(0), 1), DropdownKeyStep::Select(1));
        assert_eq!(
            dropdown_key_step(3, Some(2), -1),
            DropdownKeyStep::Select(1)
        );
        assert_eq!(dropdown_key_step(3, Some(2), 1), DropdownKeyStep::PastEdge);
        assert_eq!(dropdown_key_step(3, Some(0), -1), DropdownKeyStep::PastEdge);
    }
}
