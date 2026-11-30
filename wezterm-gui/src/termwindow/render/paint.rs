use crate::termwindow::{RenderFrame, TermWindowNotif, UIItemType};
use ::window::bitmaps::atlas::OutOfTextureSpace;
use ::window::WindowOps;
use anyhow::Context;
use smol::Timer;
use std::time::{Duration, Instant};
use wezterm_font::ClearShapeCache;

/// The layer floating menus paint on.
const MENU_ZINDEX: i8 = 20;
/// The Worktree and Changes panels and the pane toolbelts: above the panes
/// and the sidebar, below the z-index 10 tab bar and docked input and the
/// menus.
const PANEL_ZINDEX: i8 = 5;
/// An auto-hidden sidebar while it is open: over the panels.
const SIDEBAR_FLOAT_ZINDEX: i8 = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AllowImage {
    Yes,
    Scale(usize),
    No,
}

impl crate::TermWindow {
    pub fn paint_impl(&mut self, frame: &mut RenderFrame) {
        self.num_frames += 1;
        // If nothing on screen needs animating, then we can avoid
        // invalidating as frequently
        *self.has_animation.borrow_mut() = None;
        // Cleared with it, and for the same reason: only this frame's sidebar
        // may claim the unfocused-animation exemption below. A sidebar that is
        // switched off, scrolled away, or simply idle never re-raises it.
        self.sidebar_wants_animation.set(false);
        // Start with the assumption that we should allow images to render
        self.allow_images = AllowImage::Yes;

        // Before the passes, so this frame's sidebar lock shows the hold the
        // pane's current prompt state calls for. Only the focused window
        // reads the pty; the others just keep their (absent) hold.
        if self.focused.is_some() {
            self.sync_secure_input();
        }

        let start = Instant::now();

        {
            let diff = start.duration_since(self.last_fps_check_time);
            if diff > Duration::from_secs(1) {
                let seconds = diff.as_secs_f32();
                self.fps = self.num_frames as f32 / seconds;
                self.num_frames = 0;
                self.last_fps_check_time = start;
            }
        }

        'pass: for pass in 0.. {
            match self.paint_pass() {
                Ok(_) => match self.render_state.as_mut().unwrap().allocated_more_quads() {
                    Ok(allocated) => {
                        if !allocated {
                            break 'pass;
                        }
                        self.invalidate_fancy_tab_bar();
                        self.invalidate_modal();
                    }
                    Err(err) => {
                        log::error!("{:#}", err);
                        break 'pass;
                    }
                },
                Err(err) => {
                    if let Some(&OutOfTextureSpace {
                        size: Some(size),
                        current_size,
                    }) = err.root_cause().downcast_ref::<OutOfTextureSpace>()
                    {
                        let result = if pass == 0 {
                            // Let's try clearing out the atlas and trying again
                            // self.clear_texture_atlas()
                            log::trace!("recreate_texture_atlas");
                            self.recreate_texture_atlas(Some(current_size))
                        } else {
                            log::trace!("grow texture atlas to {}", size);
                            self.recreate_texture_atlas(Some(size))
                        };
                        self.invalidate_fancy_tab_bar();
                        self.invalidate_modal();

                        if let Err(err) = result {
                            self.allow_images = match self.allow_images {
                                AllowImage::Yes => AllowImage::Scale(2),
                                AllowImage::Scale(2) => AllowImage::Scale(4),
                                AllowImage::Scale(4) => AllowImage::Scale(8),
                                AllowImage::Scale(8) => AllowImage::No,
                                AllowImage::No | _ => {
                                    log::error!(
                                        "Failed to {} texture: {}",
                                        if pass == 0 { "clear" } else { "resize" },
                                        err
                                    );
                                    break 'pass;
                                }
                            };

                            log::info!(
                                "Not enough texture space ({:#}); \
                                     will retry render with {:?}",
                                err,
                                self.allow_images,
                            );
                        }
                    } else if err.root_cause().downcast_ref::<ClearShapeCache>().is_some() {
                        self.invalidate_fancy_tab_bar();
                        self.invalidate_modal();
                        self.shape_generation += 1;
                        self.shape_cache.borrow_mut().clear();
                        self.line_to_ele_shape_cache.borrow_mut().clear();
                    } else {
                        log::error!("paint_pass failed: {:#}", err);
                        break 'pass;
                    }
                }
            }
        }
        log::debug!("paint_impl before call_draw elapsed={:?}", start.elapsed());

        self.call_draw(frame).ok();
        self.last_frame_duration = start.elapsed();
        log::debug!(
            "paint_impl elapsed={:?}, fps={}",
            self.last_frame_duration,
            self.fps
        );
        metrics::histogram!("gui.paint.impl").record(self.last_frame_duration);
        metrics::histogram!("gui.paint.impl.rate").record(1.);

        // If self.has_animation is some, then the last render detected
        // image attachments with multiple frames, so we also need to
        // invalidate the viewport when the next frame is due
        //
        // Unfocused windows are skipped so background image playback costs
        // nothing, which is upstream behaviour and stays that way. The sidebar
        // opts out of that rule for its own deadlines only: agent throbbers are
        // there to be watched from another app, so they are useless if they
        // freeze the moment the window loses focus.
        if self.focused.is_some() || self.sidebar_wants_animation.get() {
            if let Some(next_due) = *self.has_animation.borrow() {
                let prior = self.scheduled_animation.borrow_mut().take();
                match prior {
                    Some(prior) if prior <= next_due => {
                        // Already due before that time
                    }
                    _ => {
                        self.scheduled_animation.borrow_mut().replace(next_due);
                        let window = self.window.clone().take().unwrap();
                        promise::spawn::spawn(async move {
                            Timer::at(next_due).await;
                            let win = window.clone();
                            window.notify(TermWindowNotif::Apply(Box::new(move |tw| {
                                tw.scheduled_animation.borrow_mut().take();
                                if tw.tab_bar.next_progress_frame_due().is_some() {
                                    tw.update_title_post_status();
                                }
                                win.invalidate();
                            })));
                        })
                        .detach();
                    }
                }
            }
        }
    }

    pub fn paint_modal(&mut self) -> anyhow::Result<()> {
        if let Some(modal) = self.get_modal() {
            for computed in modal.computed_element(self)?.iter() {
                let mut ui_items = computed.ui_items();

                let gl_state = self.render_state.as_ref().unwrap();
                self.render_element(&computed, gl_state, None)?;

                self.ui_items.append(&mut ui_items);
            }
        }

        Ok(())
    }

    pub fn paint_pass(&mut self) -> anyhow::Result<()> {
        {
            let gl_state = self.render_state.as_ref().unwrap();
            for layer in gl_state.layers.borrow().iter() {
                layer.clear_quad_allocation();
            }
        }

        // Clear out UI item positions; we'll rebuild these as we render
        self.ui_items.clear();

        let panes = self.get_panes_to_render();
        let focused = self.focused.is_some();
        let window_is_transparent =
            !self.window_background.is_empty() || self.config.window_background_opacity != 1.0;

        let start = Instant::now();
        let gl_state = self.render_state.as_ref().unwrap();
        let layer = gl_state
            .layer_for_zindex(0)
            .context("layer_for_zindex(0)")?;
        let mut layers = layer.quad_allocator();
        log::trace!("quad map elapsed {:?}", start.elapsed());
        metrics::histogram!("quad.map").record(start.elapsed());

        let mut paint_terminal_background = false;

        // Render the full window background
        match (self.window_background.is_empty(), self.allow_images) {
            (false, AllowImage::Yes | AllowImage::Scale(_)) => {
                let bg_color = self.palette().background.to_linear();

                let top = panes
                    .iter()
                    .find(|p| p.is_active)
                    .map(|p| match self.get_viewport(p.pane.pane_id()) {
                        Some(top) => top,
                        None => p.pane.get_dimensions().physical_top,
                    })
                    .unwrap_or(0);

                let loaded_any = self
                    .render_backgrounds(bg_color, top)
                    .context("render_backgrounds")?;

                if !loaded_any {
                    // Either there was a problem loading the background(s)
                    // or they haven't finished loading yet.
                    // Use the regular terminal background until that changes.
                    paint_terminal_background = true;
                }
            }
            _ if window_is_transparent => {
                // Avoid doubling up the background color: the panes
                // will render out through the padding so there
                // should be no gaps that need filling in
            }
            _ => {
                paint_terminal_background = true;
            }
        }

        if paint_terminal_background {
            // Regular window background color
            let background = if panes.len() == 1 {
                // If we're the only pane, use the pane's palette
                // to draw the padding background
                panes[0].pane.palette().background
            } else {
                self.palette().background
            }
            .to_linear()
            .mul_alpha(self.config.window_background_opacity);

            self.filled_rectangle(
                &mut layers,
                0,
                euclid::rect(
                    0.,
                    0.,
                    self.dimensions.pixel_width as f32,
                    self.dimensions.pixel_height as f32,
                ),
                background,
            )
            .context("filled_rectangle for window background")?;
        }

        // Before any pane: the panel's height feeds every pane's wrap zone.
        self.diff_panel_update_input_ceiling(&panes);
        let mut toolbelt_panes = Vec::with_capacity(panes.len());
        for pos in panes {
            if pos.is_active && focused {
                pos.pane.advise_focus();
                mux::Mux::get().record_focus_for_current_identity(pos.pane.pane_id());
            }
            self.paint_pane(&pos, &mut layers).context("paint_pane")?;
            // After painting: the IME cursor follows the row wrapping around
            // the Changes panel that this paint just laid out.
            if pos.is_active {
                self.update_text_cursor(&pos);
            }
            toolbelt_panes.push(pos);
        }
        self.diff_panel_retain_wraps(
            &toolbelt_panes
                .iter()
                .map(|pos| pos.pane.pane_id())
                .collect(),
        );

        self.paint_scrollbar_edge_overlay(&mut layers)
            .context("paint_scrollbar_edge_overlay")?;

        if let Some(pane) = self.get_active_pane_or_overlay() {
            let splits = self.get_splits();
            for split in &splits {
                self.paint_split(&mut layers, split, &pane)
                    .context("paint_split")?;
            }
        }

        // An auto-hidden sidebar that is open lies over whatever is beside
        // its strip, the panels included, so it is painted after them.
        let sidebar_floats = self.sidebar_is_active()
            && self.config.sidebar_auto_hide
            && self.sidebar_auto_hide_open;
        if self.sidebar_is_active() {
            if !sidebar_floats {
                self.paint_sidebar(&mut layers).context("paint_sidebar")?;
            }
        } else if self.show_tab_bar {
            self.paint_tab_bar(&mut layers).context("paint_tab_bar")?;
        }

        self.paint_window_borders(&mut layers)
            .context("paint_window_borders")?;
        drop(layers);

        // The panels float on a layer of their own: chrome text sits on the
        // top sub-layer of whatever layer it is in, so on the panes' layer
        // the sidebar's labels showed through a panel's fill. Before the
        // menus so they still float above it, after the panes and the
        // sidebar so a floating panel wins clicks over what it covers.
        {
            let gl_state = self.render_state.as_ref().unwrap();
            let layer = gl_state
                .layer_for_zindex(PANEL_ZINDEX)
                .context("layer_for_zindex(PANEL_ZINDEX)")?;
            let mut layers = layer.quad_allocator();
            self.paint_file_tree(&mut layers)
                .context("paint_file_tree")?;
            self.paint_diff_panel(&mut layers)
                .context("paint_diff_panel")?;

            // After the Changes panel: by default the strip keeps clear of
            // it, and one the user dragged onto it is meant to be on top of
            // it, both drawn and for clicks.
            // Every pane, not only the focused one: the strip used to vanish
            // from an agent the moment focus moved to the pane beside it.
            self.begin_pane_toolbelts();
            for pos in &toolbelt_panes {
                self.paint_pane_toolbelt(&mut layers, pos)
                    .context("paint_pane_toolbelt")?;
            }
        }

        // After the panels, on a layer above theirs: drawn over them, and
        // its rows win clicks over theirs.
        if sidebar_floats {
            let gl_state = self.render_state.as_ref().unwrap();
            let layer = gl_state
                .layer_for_zindex(SIDEBAR_FLOAT_ZINDEX)
                .context("layer_for_zindex(SIDEBAR_FLOAT_ZINDEX)")?;
            let mut layers = layer.quad_allocator();
            self.paint_sidebar(&mut layers).context("paint_sidebar")?;
        }
        self.paint_docked_input().context("paint_docked_input")?;
        self.paint_menus().context("paint_menus")?;
        self.paint_modal().context("paint_modal")?;

        Ok(())
    }

    /// Every floating menu, on a layer of their own: above the panes, the
    /// sidebar and the z-index 10 tab bar and docked input, below modals.
    /// Sharing the panes' layer let its cursors, split lines and scrollbars,
    /// which sit on a higher sub-layer than a menu's fill, draw through it.
    ///
    /// Hit testing walks `ui_items` in reverse, so painting these last among
    /// everything they cover also makes their rows win clicks.
    fn paint_menus(&mut self) -> anyhow::Result<()> {
        let gl_state = self.render_state.as_ref().unwrap();
        let layer = gl_state
            .layer_for_zindex(MENU_ZINDEX)
            .context("layer_for_zindex(MENU_ZINDEX)")?;
        let mut layers = layer.quad_allocator();
        self.dropdown_key_rows.clear();
        self.paint_agent_row_menu(&mut layers)
            .context("paint_agent_row_menu")?;
        self.paint_pane_copy_menu(&mut layers)
            .context("paint_pane_copy_menu")?;
        self.paint_agent_launch_menu(&mut layers)
            .context("paint_agent_launch_menu")?;
        self.paint_sessions_menu(&mut layers)
            .context("paint_sessions_menu")?;
        self.paint_new_tab_menu(&mut layers)
            .context("paint_new_tab_menu")?;
        self.paint_close_tab_menu(&mut layers)
            .context("paint_close_tab_menu")?;
        self.paint_sidebar_context_menu(&mut layers)
            .context("paint_sidebar_context_menu")?;
        self.paint_sidebar_swatch(&mut layers)
            .context("paint_sidebar_swatch")?;
        self.paint_ssh_launch_menu(&mut layers)
            .context("paint_ssh_launch_menu")?;
        self.paint_usage_menu(&mut layers)
            .context("paint_usage_menu")?;
        self.paint_file_tree_menu(&mut layers)
            .context("paint_file_tree_menu")?;
        self.paint_sidebar_search_results(&mut layers)
            .context("paint_sidebar_search_results")?;
        self.settle_dropdown_key_selection();
        self.paint_chrome_tooltip(&mut layers)
            .context("paint_chrome_tooltip")?;
        self.paint_assist_card(&mut layers)
            .context("paint_assist_card")?;
        // Last, over everything: they take the whole window.
        self.paint_tab_palette(&mut layers)
            .context("paint_tab_palette")?;
        self.paint_chrome_dialog(&mut layers)
            .context("paint_chrome_dialog")?;
        self.paint_ssh_setup(&mut layers)
            .context("paint_ssh_setup")?;
        Ok(())
    }

    fn paint_scrollbar_edge_overlay(
        &mut self,
        layers: &mut crate::quad::TripleLayerQuadAllocator,
    ) -> anyhow::Result<()> {
        if !self.show_scroll_bar {
            return Ok(());
        }

        let pane = match self.get_active_pane_or_overlay() {
            Some(pane) => pane,
            None => return Ok(()),
        };

        let border = self.get_os_border();
        let padding = self.effective_right_padding(&self.config) as f32;
        if padding <= 0. {
            return Ok(());
        }

        let current_viewport = self.get_viewport(pane.pane_id());
        // Nothing beyond the current viewport to scroll to (a fresh pane, or
        // one pinned to the alternate/managed screen some full-screen TUIs
        // use): a thumb spanning the whole track reads as "stuck", so skip
        // drawing it entirely rather than show a misleading permanently-full
        // bar. The same geometry drives render/pane.rs's hit-test
        // registration and the drag handler.
        let Some(geometry) = self.scroll_bar_geometry(&*pane, current_viewport) else {
            return Ok(());
        };

        let (thumb_x, gutter_w) = self.scroll_bar_gutter();
        let on_left = self.scroll_bar_on_left();
        let mouse_over_scrollbar = self.current_mouse_event.as_ref().is_some_and(|event| {
            event.coords.x >= thumb_x as isize
                && event.coords.x <= (thumb_x + gutter_w) as isize
                && event.coords.y >= geometry.track_top as isize
                && event.coords.y <= geometry.track_bottom as isize
        });
        let dragging_scrollbar = matches!(
            self.dragging.as_ref().map(|(item, _)| &item.item_type),
            Some(UIItemType::ScrollThumb)
        );
        let expanded = !self.config.scroll_bar_auto_hide
            || mouse_over_scrollbar
            || dragging_scrollbar
            || current_viewport.is_some();

        let dpi_scale = (self.dimensions.dpi as f32 / 96.).clamp(1., 2.5);
        let edge_gap = (8. * dpi_scale).clamp(8., 20.);
        let track_width = if expanded {
            (10. * dpi_scale).clamp(9., 16.)
        } else {
            (6. * dpi_scale).clamp(5., 9.)
        };
        // Kept `edge_gap` off the outer edge of its strip: the window's
        // edge on the right, the panes' far side on the left.
        let visible_track_x = if on_left {
            thumb_x as f32 + edge_gap
        } else {
            let visual_right = self.dimensions.pixel_width as f32
                - border.right.get() as f32
                - self.diff_panel_right_reserved() as f32
                - edge_gap;
            visual_right - track_width
        };
        let foreground = self.palette().foreground.to_linear();
        let color = foreground.mul_alpha(if expanded { 0.56 } else { 0.44 });

        self.sidebar_pill_fill(
            layers,
            2,
            euclid::rect(
                visible_track_x,
                geometry.thumb_top() as f32,
                track_width,
                geometry.thumb.height as f32,
            ),
            track_width * 0.5,
            color,
        )?;

        Ok(())
    }
}
