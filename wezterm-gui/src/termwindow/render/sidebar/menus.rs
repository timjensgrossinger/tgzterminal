//! The sidebar's dropdowns: the agent launcher, the new-tab menu, the
//! close-tab menu and the right-click context menus.

use super::*;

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

impl crate::TermWindow {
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
}
