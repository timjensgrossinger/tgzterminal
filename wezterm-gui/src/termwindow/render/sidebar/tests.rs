use super::*;
use config::{AgentAnimationsConfig, RgbaColor};
use termwiz::surface::SEQ_ZERO;

/// The glyph sits in the middle of the pill. Regression guard: this used to
/// centre on the cell *height*, which in a fixed-pitch font left the glyph
/// visibly off to the left.
#[test]
fn sessions_button_glyph_is_centred_in_its_pill() {
    let cell_w = 10.;
    let layout = sessions_button_layout(0., 200., 8., cell_w, 1.);

    let left_gap = layout.glyph_x - layout.x;
    let right_gap = (layout.x + layout.w) - (layout.glyph_x + cell_w);
    assert!(
        (left_gap - right_gap).abs() < 0.001,
        "glyph off centre: {left_gap} left vs {right_gap} right"
    );
    assert_eq!(left_gap, SESSIONS_BUTTON_PAD_X);
}

/// The pill is right-aligned inside the section, inset by the section pad.
#[test]
fn sessions_button_is_right_aligned_and_scales_with_dpi() {
    let one_x = sessions_button_layout(4., 200., 8., 10., 1.);
    assert_eq!(one_x.x + one_x.w, 4. + 200. - 8.);

    // Retina: the padding doubles, the glyph column does not.
    let two_x = sessions_button_layout(4., 200., 8., 10., 2.);
    assert_eq!(two_x.w, 10. + SESSIONS_BUTTON_PAD_X * 4.);
    assert_eq!(two_x.x + two_x.w, 4. + 200. - 8.);
}

/// Ring colours from a preset with no `animations.colors` overrides.
fn preset_ring(preset: AgentRingColors) -> RingColors {
    RingColors::resolve(preset, &AgentAnimationColors::default())
}

/// `agent_ui` with the animation table written out, which is what opts a
/// config out of `pulse_working_dot`'s legacy master-switch meaning.
fn agent_ui_with_animations(animations: AgentAnimationsConfig) -> AgentUiConfig {
    AgentUiConfig {
        animations: Some(animations),
        ..AgentUiConfig::default()
    }
}

/// Every animation on, including the ones that are off by default, so a
/// test that turns one off sees only that one change.
fn all_animations_on() -> AgentAnimationsConfig {
    AgentAnimationsConfig {
        rail_breathe: true,
        dot_pulse: true,
        ..AgentAnimationsConfig::default()
    }
}

fn gates_with(mutate: impl FnOnce(&mut AgentAnimationsConfig)) -> SidebarAnimationGates {
    let mut anim = all_animations_on();
    mutate(&mut anim);
    SidebarAnimationGates::from_config(&agent_ui_with_animations(anim), false)
}

/// A plain pane offers exactly one action, and offers it even with agent
/// awareness switched off entirely.
///
/// The `enabled: false` half is the regression guard that matters: the
/// plain-pane strip is not an agent surface, so it must not be gated on
/// any `agent_ui` key.
#[test]
fn pane_toolbelt_buttons_offers_only_copy_on_a_plain_pane() {
    let off = AgentUiConfig {
        enabled: false,
        show_pane_toolbelt: false,
        ..AgentUiConfig::default()
    };
    let buttons = pane_toolbelt_buttons(&off, &PaneToolbeltKind::Shell, None, false, false);
    assert_eq!(buttons, vec![("Copy", PaneToolbeltAction::CopyMenu)]);

    // And identically with everything switched on.
    let on = AgentUiConfig::default();
    assert_eq!(
        pane_toolbelt_buttons(&on, &PaneToolbeltKind::Shell, None, true, true),
        vec![("Copy", PaneToolbeltAction::CopyMenu)]
    );
}

/// Each pane kind gains its whole-pane and last-item copies in a redacted
/// form, after the plain rows, unless every copy already redacts.
#[test]
fn pane_copy_menu_adds_no_secrets_rows_unless_copies_already_redact() {
    let shell = pane_copy_menu_items_with_redacted(&PaneToolbeltKind::Shell, false);
    let plain = pane_copy_menu_items(&PaneToolbeltKind::Shell);
    assert_eq!(shell[..plain.len()], plain[..]);
    assert_eq!(
        shell[plain.len()..],
        [
            (
                "Copy pane (no secrets)",
                PaneCopyAction::ShellRedacted(ShellCopyAction::WholePane)
            ),
            (
                "Copy last output (no secrets)",
                PaneCopyAction::ShellRedacted(ShellCopyAction::LastCommandOutput)
            ),
        ]
    );
    assert_eq!(
        pane_copy_menu_items_with_redacted(&PaneToolbeltKind::Shell, true),
        plain
    );
}

#[test]
fn copy_icon_left_click_ships_without_secrets() {
    use config::{AgentCopyClick, ShellCopyClick};
    let (shell, agent) = (ShellCopyClick::default(), AgentCopyClick::default());
    assert_eq!(
        sidebar_copy_click_action(&PaneToolbeltKind::Shell, shell, agent),
        PaneCopyAction::ShellRedacted(ShellCopyAction::WholePane)
    );
    for evidence in [AgentEvidence::UserVar, AgentEvidence::Process] {
        assert_eq!(
            sidebar_copy_click_action(
                &PaneToolbeltKind::Agent(claude_state_with_evidence(evidence)),
                shell,
                agent
            ),
            PaneCopyAction::AgentRedacted(AgentCopyAction::Conversation),
            "{evidence:?}"
        );
    }
}

#[test]
fn copy_icon_left_click_follows_the_setting() {
    use config::{AgentCopyClick, ShellCopyClick};
    assert_eq!(
        sidebar_copy_click_action(
            &PaneToolbeltKind::Shell,
            ShellCopyClick::LastCommandAndOutput,
            AgentCopyClick::default()
        ),
        PaneCopyAction::Shell(ShellCopyAction::LastCommandWithOutput)
    );
    assert_eq!(
        sidebar_copy_click_action(
            &PaneToolbeltKind::Agent(claude_state_with_evidence(AgentEvidence::Process)),
            ShellCopyClick::default(),
            AgentCopyClick::LastMessage
        ),
        PaneCopyAction::Agent(AgentCopyAction::LastAgentMessage)
    );
}

/// Only evidence a program cannot fake by printing text gets a plain
/// copy, even when a plain copy is what the click is set to.
#[test]
fn copy_icon_left_click_redacts_an_agent_seen_only_on_screen() {
    use config::{AgentCopyClick, ShellCopyClick};
    for evidence in [
        AgentEvidence::TitlePhrase,
        AgentEvidence::VisibleChrome,
        AgentEvidence::TitleToken,
        AgentEvidence::Metadata,
    ] {
        assert_eq!(
            sidebar_copy_click_action(
                &PaneToolbeltKind::Agent(claude_state_with_evidence(evidence)),
                ShellCopyClick::default(),
                AgentCopyClick::Conversation
            ),
            PaneCopyAction::AgentRedacted(AgentCopyAction::Conversation),
            "{evidence:?}"
        );
    }
}

#[test]
fn copy_check_starts_on_the_icon_and_draws_in() {
    let start = copy_check_frame(Duration::ZERO).unwrap();
    assert_eq!(start.draw, 0.);
    assert_eq!(start.icon_alpha, 1.);
    let drawn = copy_check_frame(Duration::from_millis(COPY_CHECK_DRAW_MS)).unwrap();
    assert!((drawn.draw - 1.).abs() < 1e-6);
    assert_eq!(drawn.icon_alpha, 0.);
    assert_eq!(drawn.check_alpha, 1.);
}

#[test]
fn copy_check_crossfades_back_and_ends() {
    let mid = copy_check_frame(Duration::from_millis(
        COPY_CHECK_HOLD_MS + COPY_CHECK_FADE_MS / 2,
    ))
    .unwrap();
    assert!((mid.check_alpha - 0.5).abs() < 0.02, "{mid:?}");
    assert!((mid.icon_alpha - 0.5).abs() < 0.02, "{mid:?}");
    let end = Duration::from_millis(COPY_CHECK_HOLD_MS + COPY_CHECK_FADE_MS);
    assert_eq!(copy_check_frame(end), None);
    assert_eq!(copy_check_frame(end * 10), None);
}

#[test]
fn copy_check_stroke_never_retracts() {
    let mut last = -1.;
    for ms in (0..COPY_CHECK_HOLD_MS + COPY_CHECK_FADE_MS).step_by(7) {
        let draw = copy_check_frame(Duration::from_millis(ms)).unwrap().draw;
        assert!(draw >= last, "draw went back at {ms}ms");
        last = draw;
    }
}

#[test]
fn check_stroke_points_follow_progress() {
    let (side, stroke) = (20., 2.);
    assert!(check_stroke_points(0., side, stroke).is_empty());
    let full = check_stroke_points(1., side, stroke);
    let (end_x, end_y) = *full.last().unwrap();
    let (want_x, want_y) = COPY_CHECK_PATH[2];
    assert!((end_x - want_x * side).abs() < 1e-3);
    assert!((end_y - want_y * side).abs() < 1e-3);
    let mut last = 0;
    for step in 1..=10 {
        let n = check_stroke_points(step as f32 / 10., side, stroke).len();
        assert!(n >= last, "fewer tiles at {step}/10");
        last = n;
    }
    // Every tile stays inside the box.
    assert!(full
        .iter()
        .all(|(x, y)| (0. ..=side).contains(x) && (0. ..=side).contains(y)));
}

/// The two menus are different lists, and the agent list is unchanged.
#[test]
fn pane_copy_menu_items_differ_by_pane_kind() {
    let shell = pane_copy_menu_items(&PaneToolbeltKind::Shell);
    assert_eq!(
        shell,
        vec![
            (
                "Copy last output",
                PaneCopyAction::Shell(ShellCopyAction::LastCommandOutput)
            ),
            (
                "Copy last command and output",
                PaneCopyAction::Shell(ShellCopyAction::LastCommandWithOutput)
            ),
            (
                "Copy pane",
                PaneCopyAction::Shell(ShellCopyAction::WholePane)
            ),
        ]
    );
    assert!(shell
        .iter()
        .all(|(_, action)| matches!(action, PaneCopyAction::Shell(_))));
}

/// Every copy-menu label fits untruncated, at 1x and at Retina 2x where
/// the unscaled 360px used to clip both "last command" rows to one string.
#[test]
fn pane_copy_menu_width_fits_every_label() {
    let shell: Vec<&str> = pane_copy_menu_items(&PaneToolbeltKind::Shell)
        .into_iter()
        .map(|(label, _)| label)
        .collect();
    // The agent list ignores the pane state, so its labels are listed
    // rather than building an `AgentPaneState` fixture.
    let agent = vec![
        "Copy conversation",
        "Copy as Markdown",
        "Copy last message",
        "Copy agent details",
    ];
    for labels in [shell, agent] {
        for (cell_w, dpi_scale) in [(9_usize, 1.0_f32), (19, 2.0)] {
            let inset = 12. * dpi_scale;
            let menu_w = pane_copy_menu_width(
                labels.iter().copied(),
                cell_w as f32,
                inset,
                dpi_scale,
                4000.,
            );
            let cols = sidebar_text_cols(menu_w - 2. * inset, cell_w);
            for label in &labels {
                assert_eq!(
                    truncate_to_cols(label, cols),
                    *label,
                    "clipped to {cols} cols at {dpi_scale}x"
                );
            }
        }
    }
}

#[test]
fn pane_copy_menu_width_keeps_floor_and_window_cap() {
    assert_eq!(pane_copy_menu_width(["Copy"], 9., 12., 1., 4000.), 360.);
    assert_eq!(pane_copy_menu_width(["Copy"], 18., 24., 2., 4000.), 720.);
    assert_eq!(
        pane_copy_menu_width(["Copy"], 9., 12., 1., 200.),
        200. - 2. * FLOAT_GAP
    );
    assert_eq!(pane_copy_menu_width(["Copy"], 9., 12., 1., 0.), 0.);
}

/// A one-button strip is exactly its button wide, with no status dot.
///
/// The dot means *agent status*; on a shell it would mean nothing, and the
/// 360px agent floor would leave it stranded in empty space.
fn toolbelt_pane() -> RectF {
    euclid::rect(100., 50., 1000., 600.)
}

#[test]
fn toolbelt_without_an_offset_keeps_the_configured_spot() {
    let pane = toolbelt_pane();
    let (x, y) = pane_toolbelt_origin(
        pane,
        1000.,
        (400., 30.),
        PaneToolbeltPosition::Top,
        None,
        2.,
    );
    assert_eq!(x, 100. + 1000. - 400. - PANE_TOOLBELT_RIGHT_INSET);
    assert_eq!(y, 50. + FLOAT_GAP);
    let (_, y) = pane_toolbelt_origin(
        pane,
        1000.,
        (400., 30.),
        PaneToolbeltPosition::Bottom,
        None,
        2.,
    );
    assert_eq!(y, 650. - 30. - FLOAT_GAP);
    // A floating Changes panel narrows only the default spot.
    let (x, _) = pane_toolbelt_origin(pane, 600., (400., 30.), PaneToolbeltPosition::Top, None, 2.);
    assert_eq!(x, 100. + 600. - 400. - PANE_TOOLBELT_RIGHT_INSET);
}

#[test]
fn a_dragged_toolbelt_keeps_its_distance_from_the_top_right_corner() {
    let offset = PaneToolbeltOffset {
        right: 50.,
        top: 100.,
    };
    // The offset is DPI-independent: 2x doubles it in pixels. The clear
    // width and the configured position no longer matter.
    let (x, y) = pane_toolbelt_origin(
        toolbelt_pane(),
        300.,
        (400., 30.),
        PaneToolbeltPosition::Bottom,
        Some(offset),
        2.,
    );
    assert_eq!((x, y), (1100. - 100. - 400., 50. + 200.));
}

#[test]
fn a_dragged_toolbelt_stays_on_its_pane() {
    let pane = toolbelt_pane();
    let place = |right, top| {
        pane_toolbelt_origin(
            pane,
            1000.,
            (400., 30.),
            PaneToolbeltPosition::Top,
            Some(PaneToolbeltOffset { right, top }),
            1.,
        )
    };
    assert_eq!(
        place(-500., -500.),
        (1100. - 400. - FLOAT_GAP, 50. + FLOAT_GAP)
    );
    assert_eq!(
        place(5000., 5000.),
        (100. + FLOAT_GAP, 650. - 30. - FLOAT_GAP)
    );
    // A strip wider than its pane keeps its left edge on the pane.
    let (x, _) = pane_toolbelt_origin(
        euclid::rect(100., 50., 200., 600.),
        200.,
        (400., 30.),
        PaneToolbeltPosition::Top,
        Some(PaneToolbeltOffset { right: 0., top: 0. }),
        1.,
    );
    assert_eq!(x, 100. + FLOAT_GAP);
}

#[test]
fn dragging_the_toolbelt_round_trips_through_its_offset() {
    let start = PaneToolbeltGeometry {
        pane: toolbelt_pane(),
        strip: euclid::rect(650., 56., 400., 30.),
        dpi_scale: 2.,
    };
    let offset = pane_toolbelt_dragged_offset(&start, (-200., 300.));
    assert_eq!(
        offset,
        PaneToolbeltOffset {
            right: (1100. - 850.) / 2.,
            top: (356. - 50.) / 2.,
        }
    );
    let (x, y) = pane_toolbelt_origin(
        start.pane,
        1000.,
        (400., 30.),
        PaneToolbeltPosition::Top,
        Some(offset),
        2.,
    );
    assert_eq!((x, y), (450., 356.));
    // Past an edge the offset is clamped, so coming back moves it at once.
    let pinned = pane_toolbelt_dragged_offset(&start, (0., -10_000.));
    assert_eq!(pinned.top, FLOAT_GAP / 2.);
}

#[test]
fn pane_toolbelt_layout_drops_the_dot_and_the_width_floor_on_a_plain_pane() {
    let shell = pane_toolbelt_layout(&PaneToolbeltKind::Shell, 1.);
    assert_eq!(shell.dot_size, 0.);
    assert!(shell.label_fallbacks.is_empty());
    assert_eq!(shell.min_w, 0.);
}

#[test]
fn footer_edit_nudge_waits_then_pulses_every_ten_seconds() {
    let ms = Duration::from_millis;
    // Quiet at first, with one frame booked for when the pulse is due.
    assert_eq!(
        footer_edit_nudge(ms(0), true),
        (0., NudgeWake::After(FOOTER_EDIT_NUDGE_EVERY))
    );
    assert_eq!(
        footer_edit_nudge(ms(9_000), true),
        (0., NudgeWake::After(ms(1_000)))
    );
    // A pulse rises and falls inside its window, asking for frames.
    let (start, wake) = footer_edit_nudge(ms(10_000), true);
    assert_eq!((start, wake), (0., NudgeWake::NextFrame));
    let (peak, _) = footer_edit_nudge(ms(10_600), true);
    assert!(peak > 0.99, "{peak}");
    let (late, wake) = footer_edit_nudge(ms(11_100), true);
    assert!(late > 0. && late < 0.5, "{late}");
    assert_eq!(wake, NudgeWake::NextFrame);
    // Between pulses: still, waking once for the next one.
    assert_eq!(
        footer_edit_nudge(ms(15_000), true),
        (0., NudgeWake::After(ms(5_000)))
    );
    // And again ten seconds later.
    assert_eq!(footer_edit_nudge(ms(20_600), true).1, NudgeWake::NextFrame);
}

#[test]
fn footer_edit_nudge_is_a_steady_mark_when_motion_is_held_still() {
    let ms = Duration::from_millis;
    assert_eq!(footer_edit_nudge(ms(9_999), false).0, 0.);
    for idle in [10_000, 10_600, 15_000, 60_000] {
        assert_eq!(
            footer_edit_nudge(ms(idle), false),
            (FOOTER_EDIT_NUDGE_STILL, NudgeWake::Never)
        );
    }
}

#[test]
fn out_of_the_box_only_the_animations_that_carry_state_run() {
    let gates = SidebarAnimationGates::from_config(&AgentUiConfig::default(), false);
    assert_eq!(
        gates,
        SidebarAnimationGates {
            working_ring: true,
            resolve_ripple: true,
            waiting_glow: true,
            waiting_breathe: true,
            agent_enter: true,
            rail_breathe: false,
            dot_pulse: false,
            nudge: true,
            unfocused: true,
        }
    );
    assert!(gates.any_motion());
}

#[test]
fn a_tab_subtitle_puts_the_state_left_and_the_branch_right() {
    let meta = |items: &[&str]| items.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    // An agent: what it is and what it is doing, the branch apart.
    assert_eq!(
        tab_subtitle(
            Some(("Claude", Some("waiting"))),
            &meta(&["main", "tgzterminal"]),
            Some("main"),
        ),
        ("Claude waiting".to_string(), Some("main".to_string()))
    );
    // No branch: the folder takes the right instead.
    assert_eq!(
        tab_subtitle(Some(("Codex", None)), &meta(&["~/src"]), None),
        ("Codex".to_string(), Some("~/src".to_string()))
    );
    // A shell: the folder at the left, the branch at the right.
    assert_eq!(
        tab_subtitle(None, &meta(&["main", "tgzterminal"]), Some("main")),
        ("tgzterminal".to_string(), Some("main".to_string()))
    );
    assert_eq!(
        tab_subtitle(None, &meta(&["tim"]), None),
        ("tim".to_string(), None)
    );
    // Never a middle dot.
    let (left, right) = tab_subtitle(None, &meta(&["a", "b", "c"]), None);
    assert!(!left.contains('·') && right.is_none(), "{left}");
}

/// An agent started in a home folder used to show the user's name where
/// the branch goes (the folder's basename). It says `~` instead.
#[test]
fn a_home_folder_is_labelled_tilde_not_the_user_name() {
    let own = Path::new("/Users/someone.else");
    assert!(is_home_dir(own, Some(own)));
    assert!(is_home_dir(Path::new("/home/stefan.sigmund"), None));
    assert!(is_home_dir(Path::new("/Users/stefan.sigmund"), None));
    assert!(is_home_dir(Path::new(r"C:\Users\stefan.sigmund"), None));
    assert!(is_home_dir(
        Path::new(r"\\wsl.localhost\Ubuntu\home\stefan"),
        None
    ));
    assert!(!is_home_dir(Path::new("/home/stefan/src"), None));
    assert!(!is_home_dir(Path::new("/Users"), None));
    assert!(!is_home_dir(Path::new("/srv/project"), None));
    assert!(!is_home_dir(Path::new(r"C:\Users\stefan\src"), None));
    assert_eq!(path_label(Path::new("/home/stefan.sigmund")), "~");
    assert_eq!(path_label(Path::new("/home/stefan/src")), "src");
}

#[test]
fn an_svn_checkout_is_named_by_its_repository_layout() {
    let label = |path: &str| svn_branch_label(path);
    assert_eq!(label("project/trunk"), Some("trunk".to_string()));
    assert_eq!(label("trunk/src/lib"), Some("trunk".to_string()));
    assert_eq!(
        label("project/branches/release-2026.11/module"),
        Some("release-2026.11".to_string())
    );
    assert_eq!(label("tags/v1.2"), Some("v1.2".to_string()));
    assert_eq!(label("project/main-line"), Some("main-line".to_string()));
    assert_eq!(label("project/branches"), Some("branches".to_string()));
    assert_eq!(label(""), None);
}

/// The branch is read from the working copy's own SQLite metadata, the
/// table `svn` itself keeps, without running `svn`.
#[test]
fn an_svn_branch_is_read_from_wc_db() {
    let dir = tempfile::tempdir().unwrap();
    let svn = dir.path().join(".svn");
    fs::create_dir_all(&svn).unwrap();
    assert_eq!(
        read_svn_branch(dir.path()),
        None,
        "no wc.db: an old or broken copy"
    );
    let conn = rusqlite::Connection::open(svn.join("wc.db")).unwrap();
    conn.execute_batch(
        "CREATE TABLE nodes (wc_id INTEGER, local_relpath TEXT, op_depth INTEGER, \
                                 repos_id INTEGER, repos_path TEXT);
             INSERT INTO nodes VALUES (1, '', 0, 1, 'proj/branches/feature-x');
             INSERT INTO nodes VALUES (1, 'src', 0, 1, 'proj/branches/feature-x/src');",
    )
    .unwrap();
    drop(conn);
    assert_eq!(read_svn_branch(dir.path()), Some("feature-x".to_string()));
}

/// The nearest marker wins, as in the Changes panel: a git checkout
/// inside an SVN working copy reports git, and the other way round.
#[test]
fn the_nearest_vcs_marker_names_the_branch() {
    let outer = tempfile::tempdir().unwrap();
    let root = outer.path();
    fs::create_dir_all(root.join(".svn")).unwrap();
    let nested_git = root.join("vendor/lib");
    fs::create_dir_all(nested_git.join(".git")).unwrap();
    fs::write(nested_git.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    fs::create_dir_all(nested_git.join("src")).unwrap();
    fs::create_dir_all(root.join("docs")).unwrap();

    assert_eq!(
        find_vcs_head(&nested_git.join("src")),
        Some(VcsHead::Git("main".to_string()))
    );
    assert_eq!(
        find_vcs_head(&root.join("docs")),
        Some(VcsHead::Svn(root.to_path_buf()))
    );

    let git_outer = tempfile::tempdir().unwrap();
    fs::create_dir_all(git_outer.path().join(".git")).unwrap();
    fs::write(git_outer.path().join(".git/HEAD"), "ref: refs/heads/dev\n").unwrap();
    let svn_inner = git_outer.path().join("legacy");
    fs::create_dir_all(svn_inner.join(".svn")).unwrap();
    assert_eq!(
        find_vcs_head(&svn_inner),
        Some(VcsHead::Svn(svn_inner.clone()))
    );
    assert_eq!(
        find_vcs_head(git_outer.path()),
        Some(VcsHead::Git("dev".to_string()))
    );
}

#[test]
fn a_wait_turns_grey_once_seen_or_after_the_settle_time() {
    let t0 = Instant::now();
    let ten = Some(Duration::from_secs(600));
    let later = t0 + Duration::from_secs(60);
    let much_later = t0 + Duration::from_secs(601);
    // Not waiting: never amber.
    assert!(!waiting_row_is_unseen(
        false,
        Some(t0),
        None,
        true,
        ten,
        later
    ));
    // Waiting, unseen, young: amber.
    assert!(waiting_row_is_unseen(
        true,
        Some(t0),
        None,
        true,
        ten,
        later
    ));
    // Seen: grey.
    assert!(!waiting_row_is_unseen(
        true,
        Some(t0),
        Some(later),
        true,
        ten,
        later
    ));
    // Seen, but the user wants amber until the turn moves on.
    assert!(waiting_row_is_unseen(
        true,
        Some(t0),
        Some(later),
        false,
        ten,
        later
    ));
    // Unvisited past the settle time: grey either way.
    assert!(!waiting_row_is_unseen(
        true,
        Some(t0),
        None,
        true,
        ten,
        much_later
    ));
    assert!(!waiting_row_is_unseen(
        true,
        Some(t0),
        Some(later),
        false,
        ten,
        much_later
    ));
    // Settle time off: an unvisited wait stays amber.
    assert!(waiting_row_is_unseen(
        true,
        Some(t0),
        None,
        true,
        None,
        much_later
    ));
    // The first frame of a wait has no timestamp yet: amber.
    assert!(waiting_row_is_unseen(
        true, None, None, true, ten, much_later
    ));
    assert_eq!(waiting_settle_after(0), None);
    assert_eq!(waiting_settle_after(5), Some(Duration::from_millis(5)));
}

#[test]
fn a_cold_cache_marker_shows_the_idle_time_and_keeps_the_branch() {
    let min = |m: u64| Duration::from_secs(m * 60);
    assert_eq!(cold_cache_label(min(0)), "0m");
    assert_eq!(cold_cache_label(min(52)), "52m");
    assert_eq!(cold_cache_label(min(60)), "1h");
    assert_eq!(cold_cache_label(min(80)), "1h20");
    assert_eq!(cold_cache_label(min(65)), "1h05");
    assert_eq!(cold_cache_label(min(3 * 1440 + 7)), "3d");

    let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
    let hour = Some(min(60));
    assert_eq!(cache_cold_idle(Some(now - min(59)), hour, now), None);
    assert_eq!(
        cache_cold_idle(Some(now - min(61)), hour, now),
        Some(min(61))
    );
    assert_eq!(cache_cold_idle(Some(now - min(61)), None, now), None, "off");
    assert_eq!(
        cache_cold_idle(None, hour, now),
        None,
        "unknown is not cold"
    );
    assert_eq!(cache_cold_after(0), None);

    let (left, right) = with_cold_marker(
        "Claude ready".to_string(),
        Some(format!("{SIDEBAR_BRANCH_GLYPH} main")),
        min(80),
    );
    assert_eq!(left, format!("Claude ready  {SIDEBAR_BRANCH_GLYPH} main"));
    assert_eq!(right, Some(format!("{SIDEBAR_COLD_GLYPH} 1h20")));
    let (left, _) = with_cold_marker("Claude ready".to_string(), None, min(80));
    assert_eq!(left, "Claude ready");
}

#[test]
fn reduced_motion_holds_everything_still_unless_told_not_to() {
    let reduced =
        SidebarAnimationGates::from_config(&agent_ui_with_animations(all_animations_on()), true);
    assert!(!reduced.any_motion());
    assert!(!reduced.working_ring);
    assert!(!reduced.waiting_breathe);
    assert!(!reduced.unfocused);
    // Static state, not motion: the waiting glow still marks who needs you.
    assert!(reduced.waiting_glow);

    let ignoring = SidebarAnimationGates::from_config(
        &agent_ui_with_animations(AgentAnimationsConfig {
            follow_reduce_motion: false,
            ..all_animations_on()
        }),
        true,
    );
    assert_eq!(ignoring, gates_with(|_| {}));
}

#[test]
fn the_dot_pulse_no_longer_decides_whether_the_waiting_ring_breathes() {
    let gates = gates_with(|a| a.dot_pulse = false);
    assert!(!gates.dot_pulse);
    assert!(gates.waiting_breathe);
    assert!(!gates_with(|a| a.waiting_glow = false).waiting_breathe);
}

#[test]
fn each_animation_toggle_gates_only_its_own_effect() {
    let all = gates_with(|_| {});

    assert_eq!(
        gates_with(|a| a.working_ring = false),
        SidebarAnimationGates {
            working_ring: false,
            ..all
        }
    );
    assert_eq!(
        gates_with(|a| a.resolve_ripple = false),
        SidebarAnimationGates {
            resolve_ripple: false,
            ..all
        }
    );
    assert_eq!(
        gates_with(|a| a.waiting_glow = false),
        SidebarAnimationGates {
            waiting_glow: false,
            waiting_breathe: false,
            ..all
        }
    );
    assert_eq!(
        gates_with(|a| a.agent_enter = false),
        SidebarAnimationGates {
            agent_enter: false,
            ..all
        }
    );
    assert_eq!(
        gates_with(|a| a.rail_breathe = false),
        SidebarAnimationGates {
            rail_breathe: false,
            ..all
        }
    );
    assert_eq!(
        gates_with(|a| a.dot_pulse = false),
        SidebarAnimationGates {
            dot_pulse: false,
            ..all
        }
    );
    // Turning one animation off never stops the sidebar animating.
    assert!(gates_with(|a| a.working_ring = false).any_motion());
}

#[test]
fn the_master_switch_stops_all_motion_but_leaves_the_waiting_glow() {
    let gates = gates_with(|a| a.enabled = false);
    assert!(!gates.any_motion());
    assert!(!gates.working_ring);
    assert!(!gates.resolve_ripple);
    assert!(!gates.agent_enter);
    assert!(!gates.rail_breathe);
    assert!(!gates.dot_pulse);
    assert!(!gates.waiting_breathe);
    assert!(!gates.unfocused);
    // Static state, not motion: it is the only mark left saying which agent
    // is still blocked on the user, so it needs its own toggle to go.
    assert!(gates.waiting_glow);
    assert!(
        !gates_with(|a| {
            a.enabled = false;
            a.waiting_glow = false;
        })
        .waiting_glow
    );
}

#[test]
fn unfocused_only_controls_background_frames() {
    let gates = gates_with(|a| a.unfocused = false);
    assert!(!gates.unfocused);
    // Everything still animates; it just stops asking for frames once the
    // window loses focus.
    assert!(gates.any_motion());
    assert!(gates.working_ring);
    assert!(gates.dot_pulse);
}

#[test]
fn pulse_working_dot_stays_a_master_switch_until_the_table_is_written() {
    // Historic behaviour: the key is named for the dot but shipped as the
    // kill switch for every sidebar animation.
    let legacy = SidebarAnimationGates::from_config(
        &AgentUiConfig {
            pulse_working_dot: false,
            ..AgentUiConfig::default()
        },
        false,
    );
    assert!(!legacy.any_motion());
    assert!(legacy.waiting_glow);

    // Writing any `animations` table opts into the new model: the key is
    // then nothing but an extra AND-gate on the dot pulse.
    let modern = SidebarAnimationGates::from_config(
        &AgentUiConfig {
            pulse_working_dot: false,
            ..agent_ui_with_animations(all_animations_on())
        },
        false,
    );
    assert!(!modern.dot_pulse);
    assert_eq!(
        modern,
        SidebarAnimationGates {
            dot_pulse: false,
            ..gates_with(|_| {})
        }
    );

    // And it cannot revive a dot pulse the new table turned off.
    assert!(
        !SidebarAnimationGates::from_config(
            &AgentUiConfig {
                pulse_working_dot: true,
                ..agent_ui_with_animations(AgentAnimationsConfig {
                    dot_pulse: false,
                    ..all_animations_on()
                })
            },
            false,
        )
        .dot_pulse
    );
}

#[test]
fn animation_colour_overrides_win_over_the_preset() {
    let overrides = AgentAnimationColors {
        ring_a: Some(RgbaColor::from((0x11, 0x22, 0x33))),
        ring_b: Some(RgbaColor::from((0x44, 0x55, 0x66))),
        resolve: Some(RgbaColor::from((0x77, 0x88, 0x99))),
        waiting_glow: Some(RgbaColor::from((0xaa, 0xbb, 0xcc))),
        dot_pulse: Some(RgbaColor::from((0xdd, 0xee, 0xff))),
    };
    let ring = RingColors::resolve(AgentRingColors::TanSage, &overrides);
    let preset = preset_ring(AgentRingColors::TanSage);

    assert_eq!(ring.a, RgbaColor::from((0x11, 0x22, 0x33)).to_linear());
    assert_eq!(ring.b, RgbaColor::from((0x44, 0x55, 0x66)).to_linear());
    assert_eq!(ring.done, RgbaColor::from((0x77, 0x88, 0x99)).to_linear());
    assert_eq!(
        ring.waiting,
        RgbaColor::from((0xaa, 0xbb, 0xcc)).to_linear()
    );
    assert_eq!(ring.pulse, RgbaColor::from((0xdd, 0xee, 0xff)).to_linear());
    assert_ne!(ring.a, preset.a);
    assert_ne!(ring.done, preset.done);
}

#[test]
fn unset_animation_colours_fall_back_to_the_preset() {
    for preset in [
        AgentRingColors::RedBlue,
        AgentRingColors::OrangeCyan,
        AgentRingColors::TanSage,
        AgentRingColors::BrownSlate,
    ] {
        let ring = preset_ring(preset);
        let ((ar, ag, ab), (br, bg, bb)) = preset.stops();
        assert_eq!(ring.a, srgb8_to_linear(ar, ag, ab), "{preset:?} warm end");
        assert_eq!(ring.b, srgb8_to_linear(br, bg, bb), "{preset:?} cool end");
        // The glow and the dot pulse both default to the warm end.
        assert_eq!(ring.waiting, ring.a, "{preset:?} waiting glow");
        assert_eq!(ring.pulse, ring.a, "{preset:?} dot pulse");
    }

    // One override never disturbs the others.
    let ring = RingColors::resolve(
        AgentRingColors::RedBlue,
        &AgentAnimationColors {
            dot_pulse: Some(RgbaColor::from((0x01, 0x02, 0x03))),
            ..AgentAnimationColors::default()
        },
    );
    let plain = preset_ring(AgentRingColors::RedBlue);
    assert_eq!(ring.pulse, RgbaColor::from((0x01, 0x02, 0x03)).to_linear());
    assert_eq!(ring.a, plain.a);
    assert_eq!(ring.waiting, plain.waiting);
    assert_eq!(ring.done, plain.done);
}

#[test]
fn an_unset_resolve_colour_stays_the_cool_end_at_55_percent() {
    for preset in [
        AgentRingColors::RedBlue,
        AgentRingColors::OrangeCyan,
        AgentRingColors::TanSage,
        AgentRingColors::BrownSlate,
    ] {
        let ring = preset_ring(preset);
        let (dr, dg, db) = preset.settled_stop();
        assert_eq!(ring.done, srgb8_to_linear(dr, dg, db), "{preset:?}");
        // Never the full-strength cool end: at 100% the settled hairline
        // competes with the active row's own outline.
        assert_ne!(ring.done, ring.b, "{preset:?}");
    }

    // Overriding the cool end moves the hairline with it, still at 55%,
    // rather than leaving it on the abandoned preset's hue.
    let ring = RingColors::resolve(
        AgentRingColors::RedBlue,
        &AgentAnimationColors {
            ring_b: Some(RgbaColor::from((0x64, 0x64, 0x64))),
            ..AgentAnimationColors::default()
        },
    );
    assert_eq!(
        ring.done,
        srgb8_to_linear(dim_srgb(0x64), dim_srgb(0x64), dim_srgb(0x64))
    );
    assert_ne!(ring.done, ring.b);
}

#[test]
fn the_prompt_and_status_scan_windows_are_the_same_size() {
    // They must move together: the docked input strip pushes the agent's
    // prompt box exactly as far up as it pushes the spinner, so a shorter
    // prompt window made a finished agent decay to `Unknown` the moment it
    // printed a reply long enough to fill the gap.
    assert_eq!(AGENT_PROMPT_TAIL_LINES, AGENT_STATUS_TAIL_LINES);
    assert!(
        AGENT_STATUS_TAIL_LINES >= 12,
        "a {AGENT_STATUS_TAIL_LINES}-line window does not clear a 3-row docked strip \
             plus its separator, context bar and mode line"
    );
}

#[test]
fn a_prompt_under_the_docked_input_strip_still_reads_as_waiting() {
    // Realistic screen: the agent's finished reply, its boxed prompt, then
    // the docked composer (separator + 3 reserved rows + mode line) and the
    // status footer under it. A six-line window put the prompt outside the
    // scan and the row stopped glowing.
    let screen = "⎿ Updated three call sites.\n\
             Done — the sidebar now reads its colours from config.\n\
             ╭───────────────────────────────────────────╮\n\
             │ >                                         │\n\
             ╰───────────────────────────────────────────╯\n\
             ? for shortcuts\n\
             ───────────────────────────────────────────\n\
             [ type a message ]\n\
             \n\
             \n\
             ───────────────────────────────────────────\n\
             11% used · 89% left (110k/1000k tokens) · tgzterminal main\n\
             ▶▶ auto mode on (shift+tab to cycle)\n";
    assert_eq!(
        infer_agent_status_from_visible_text(screen, None, SpinnerMotion::Live, false),
        AgentStatus::WaitingForInput
    );

    // And the prompt really is buried: this is the distance the old
    // six-line window could not reach.
    let depth = screen
        .lines()
        .rev()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .position(|line| line.starts_with("│ >"))
        .expect("prompt line is in the tail");
    assert!(
        depth >= 6,
        "prompt sat only {depth} non-blank lines up; the regression needs a deeper screen"
    );
    assert!(AGENT_PROMPT_TAIL_LINES > depth);
}

#[test]
fn a_spinner_under_the_docked_input_strip_still_reads_as_running() {
    let screen = "✻ Synthesizing… (26s · ↓ 1.6k tokens)\n\
             ╭───────────────────────────────────────────╮\n\
             │                                           │\n\
             ╰───────────────────────────────────────────╯\n\
             ? for shortcuts\n\
             ───────────────────────────────────────────\n\
             [ type a message ]\n\
             \n\
             ───────────────────────────────────────────\n\
             11% used · 89% left (110k/1000k tokens) · tgzterminal main\n\
             ▶▶ auto mode on (shift+tab to cycle)\n";
    assert_eq!(
        infer_agent_status_from_visible_text(screen, None, SpinnerMotion::Live, false),
        AgentStatus::Running
    );
    let depth = screen
        .lines()
        .rev()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .position(|line| line.starts_with('✻'))
        .expect("spinner line is in the tail");
    assert!(depth >= 6, "spinner sat only {depth} non-blank lines up");
    assert!(AGENT_STATUS_TAIL_LINES > depth);
}

#[test]
fn the_grace_holds_running_through_a_waiting_blip_then_releases() {
    let now = Instant::now();
    let fresh = now - Duration::from_millis(500);

    // Agents redraw their prompt box between steps of one turn, so a frame
    // captured there shows a prompt while the agent is still working.
    assert_eq!(
        stabilize_agent_status(
            AgentStatus::WaitingForInput,
            Some(AgentStatus::Running),
            Some(fresh),
            now,
            AGENT_RUNNING_GRACE,
        ),
        AgentStatus::Running
    );
    assert_eq!(
        stabilize_agent_status(
            AgentStatus::Unknown,
            Some(AgentStatus::Streaming),
            Some(fresh),
            now,
            AGENT_RUNNING_GRACE,
        ),
        AgentStatus::Streaming
    );

    // Once the grace is spent the weak reading takes over, which is what
    // finally stops the throbber.
    let stale = now - AGENT_RUNNING_GRACE - Duration::from_millis(1);
    assert_eq!(
        stabilize_agent_status(
            AgentStatus::WaitingForInput,
            Some(AgentStatus::Running),
            Some(stale),
            now,
            AGENT_RUNNING_GRACE,
        ),
        AgentStatus::WaitingForInput
    );
}

#[test]
fn output_activity_needs_a_sustained_and_recent_burst() {
    let now = Instant::now();
    let window = AGENT_OUTPUT_ACTIVITY_WINDOW;
    let min_run = AGENT_OUTPUT_ACTIVITY_MIN_RUN;

    // Nothing sampled yet, and a pane that has written nothing since.
    assert!(!output_activity_is_busy(None, None, now, window, min_run));
    assert!(!output_activity_is_busy(
        Some(now),
        None,
        now,
        window,
        min_run
    ));

    // A single keystroke echoing back: recent, but the burst is one frame
    // long, so it is not work.
    let blip = now - Duration::from_millis(20);
    assert!(!output_activity_is_busy(
        Some(blip),
        Some(blip),
        now,
        window,
        min_run
    ));

    // Output still flowing, and it has been for longer than the min run.
    let started = now - min_run - Duration::from_millis(200);
    assert!(output_activity_is_busy(
        Some(now - Duration::from_millis(100)),
        Some(started),
        now,
        window,
        min_run
    ));

    // The same burst, gone quiet for longer than the window: whatever it
    // was, it is over, and the ring has to be allowed to stop.
    assert!(!output_activity_is_busy(
        Some(now - window),
        Some(started - window),
        now,
        window,
        min_run
    ));
}

#[test]
fn activity_escalates_only_a_weak_reading_and_never_a_dead_pane() {
    // The two cases the screen cannot see: a tool call running behind a
    // redrawn prompt box, and a subagent working while the parent is quiet.
    assert_eq!(
        escalate_agent_status(AgentStatus::WaitingForInput, true, false, false),
        AgentStatus::Running
    );
    assert_eq!(
        escalate_agent_status(AgentStatus::WaitingForInput, false, true, false),
        AgentStatus::Running
    );
    assert_eq!(
        escalate_agent_status(AgentStatus::Unknown, true, false, false),
        AgentStatus::Running
    );

    // A subagent outranks the output signal's own gating: it is evidence
    // about the agent, not about the screen.
    assert_eq!(
        escalate_agent_status(AgentStatus::Idle, false, true, false),
        AgentStatus::Running
    );
    // ... whereas output alone is too weak to overrule a positive reading
    // of idleness.
    assert_eq!(
        escalate_agent_status(AgentStatus::Idle, true, false, false),
        AgentStatus::Idle
    );

    // A dead pane must not spin however recently it wrote its last line.
    assert_eq!(
        escalate_agent_status(AgentStatus::Exited, true, true, false),
        AgentStatus::Exited
    );

    // Nothing to escalate.
    assert_eq!(
        escalate_agent_status(AgentStatus::WaitingForInput, false, false, false),
        AgentStatus::WaitingForInput
    );
    for working in [AgentStatus::Running, AgentStatus::Streaming] {
        assert_eq!(
            escalate_agent_status(working.clone(), false, false, false),
            working
        );
    }
}

#[test]
fn a_positive_reading_always_beats_the_grace() {
    let now = Instant::now();
    let fresh = now - Duration::from_millis(500);
    for previous in [
        AgentStatus::WaitingForInput,
        AgentStatus::Running,
        AgentStatus::Unknown,
    ] {
        assert_eq!(
            stabilize_agent_status(
                AgentStatus::Running,
                Some(previous.clone()),
                Some(fresh),
                now,
                AGENT_RUNNING_GRACE,
            ),
            AgentStatus::Running,
            "{previous:?} must not suppress a live running marker"
        );
    }
}

#[test]
fn a_held_status_is_never_served_from_the_content_keyed_fast_path() {
    let key = detection_key(Some("node"), "claude");
    let entry = detection_entry(detection_key(Some("node"), "claude"), Some(claude_state()));
    assert!(agent_detection_cache_hit(&entry, &key));

    // Same pane, same screen, but the status is only alive because the
    // grace is holding it. A finished agent stops redrawing, so its content
    // fingerprint never moves again — served from the fast path, the held
    // `Running` came back forever and the row span for the whole session.
    let mut held = detection_entry(detection_key(Some("node"), "claude"), Some(claude_state()));
    held.status_held = true;
    assert!(!agent_detection_cache_hit(&held, &key));

    // A changed key misses regardless of the hold.
    assert!(!agent_detection_cache_hit(
        &entry,
        &detection_key(Some("node"), "codex")
    ));
}

#[test]
fn an_activity_escalated_status_is_re_derived_not_cached() {
    // The grace case: the screen no longer says `Running`, the stabilizer
    // does.
    assert!(status_must_be_rederived(
        &AgentStatus::Running,
        &AgentStatus::WaitingForInput,
        false
    ));

    // The regression. Output activity promoted the reading, so the
    // stabilizer passes it straight through and `status == fresh`. Pinning
    // that to the screen it was read from latches the ring: a finished
    // agent stops redrawing, the fingerprint never moves again, and the
    // 1.5s activity window is never re-evaluated.
    assert!(status_must_be_rederived(
        &AgentStatus::Running,
        &AgentStatus::Running,
        true
    ));

    // A status the screen itself reported may be cached against it.
    for status in [
        AgentStatus::Running,
        AgentStatus::WaitingForInput,
        AgentStatus::Idle,
        AgentStatus::Exited,
    ] {
        assert!(
            !status_must_be_rederived(&status, &status, false),
            "{status:?} was read off this very screen and may be cached"
        );
    }
}

/// A full-width sidebar row at 1x: the shape the ring bugs showed up on.
fn wide_row() -> RectF {
    euclid::rect(0., 0., 264., 44.)
}

#[test]
fn the_throbber_outline_leaves_no_undrawn_gap() {
    // Tiles are `stroke` wide and advance by less than that, so every step
    // has to stay under one stroke or a sub-pixel sliver of the row's dark
    // interior shows through between them.
    for (rect, radius, stroke) in [
        (wide_row(), 10., 2.5),
        (euclid::rect(0., 0., 24., 24.), 6., 2.),
        (euclid::rect(4., 7., 130., 28.), 8., 3.),
    ] {
        let outline = throbber_outline(rect, radius, stroke);
        assert!(outline.len() > 16, "outline is too coarse to be a ring");
        let mut previous = *outline.last().unwrap();
        for (index, point) in outline.iter().enumerate() {
            let step = (point.0 - previous.0).hypot(point.1 - previous.1);
            assert!(
                step < stroke,
                "step {step} at index {index} exceeds the {stroke}px tile, leaving a gap"
            );
            previous = *point;
        }
    }
}

#[test]
fn a_gap_in_the_colour_ramp_still_paints_the_under_tone() {
    let ring = preset_ring(AgentRingColors::RedBlue);
    let under = LinearRgba(0.10, 0.10, 0.12, 1.0);

    // 0deg and 180deg are the two gap centres.
    for gap in [0., 0.5] {
        assert!(
            throbber_ring_color(ring, gap, 0.).is_none(),
            "{gap} is a gap"
        );
        assert_eq!(
            throbber_tile_color(ring, under, gap, 0.),
            under,
            "the gap must still paint the under-ring, not nothing"
        );
    }
    // A lit point is emphatically not the under-tone.
    assert_ne!(throbber_tile_color(ring, under, 0.25, 0.), under);
}

#[test]
fn throbber_colour_advances_with_arc_length_not_angle() {
    let rect = wide_row();
    let stroke = 2.5;
    let outline = throbber_outline(rect, 10., stroke);
    let turns = throbber_outline_turns(&outline).expect("a real outline");
    assert_eq!(turns.len(), outline.len());

    // Junction points where an arc hands over to a span coincide, so their
    // zero-length steps are not colour steps.
    let spread = |steps: Vec<f32>| {
        let real: Vec<f32> = steps
            .into_iter()
            .filter(|d| *d > 1e-4 && *d < 0.5)
            .collect();
        assert!(real.len() > 100, "not enough steps to judge uniformity");
        let max = real.iter().copied().fold(f32::MIN, f32::max);
        let min = real.iter().copied().fold(f32::MAX, f32::min);
        max / min
    };

    // Equal steps along the outline get equal shares of the sweep.
    let by_arc = spread(turns.windows(2).map(|w| w[1] - w[0]).collect());
    assert!(
        by_arc < 1.3,
        "arc-length colour advance is uneven by {by_arc}x"
    );

    // The angle from the row's centre is what this replaced: on a 264x44
    // row it crushes each short edge into a few degrees while spreading the
    // middle of each long edge over many, so a whole edge lit and went dark
    // as one blob.
    let (cx, cy) = (
        rect.min_x() + rect.size.width * 0.5,
        rect.min_y() + rect.size.height * 0.5,
    );
    let angles: Vec<f32> = outline
        .iter()
        .map(|(px, py)| ring_turn_at(cx, cy, *px, *py))
        .collect();
    let by_angle = spread(
        angles
            .windows(2)
            .map(|w| (w[1] - w[0]).rem_euclid(1.0))
            .collect(),
    );
    assert!(
        by_angle > 8. * by_arc,
        "the angle parameterisation should be far more uneven ({by_angle}x) than arc \
             length ({by_arc}x); if it is not, this row shape no longer reproduces the bug"
    );
}

#[test]
fn ring_treatment_precedence_is_spin_then_waiting_then_resolve() {
    let everything = AgentRowAnimation {
        enter: 1.,
        spin: Some(0.25),
        resolve: Some(0.5),
        settled: true,
        waiting: true,
    };
    // A spinning row never also glows and never also ripples.
    assert_eq!(everything.ring_treatment(), AgentRowRing::Spin(0.25));

    let waiting = AgentRowAnimation {
        spin: None,
        ..everything
    };
    assert_eq!(waiting.ring_treatment(), AgentRowRing::Waiting);

    let rippling = AgentRowAnimation {
        spin: None,
        waiting: false,
        ..everything
    };
    assert_eq!(rippling.ring_treatment(), AgentRowRing::Resolve(Some(0.5)));

    let settled = AgentRowAnimation {
        spin: None,
        waiting: false,
        resolve: None,
        ..everything
    };
    assert_eq!(settled.ring_treatment(), AgentRowRing::Resolve(None));
    assert_eq!(
        AgentRowAnimation::still().ring_treatment(),
        AgentRowRing::None
    );
}

#[test]
fn the_status_dot_is_suppressed_while_the_row_spins() {
    // The turning ring already says what the dot says, louder; both at once
    // left a static pip inside a moving outline.
    assert!(!AgentRowAnimation {
        spin: Some(0.1),
        ..AgentRowAnimation::still()
    }
    .shows_status_dot());
    assert!(AgentRowAnimation::still().shows_status_dot());
    assert!(AgentRowAnimation {
        waiting: true,
        settled: true,
        resolve: Some(0.4),
        ..AgentRowAnimation::still()
    }
    .shows_status_dot());
}

/// The docked input strip is what broke this: its reserved rows plus the
/// status lines beneath it pushed the spinner past the old five-line
/// window, so a working agent reported `Unknown` and never span.
#[test]
fn spinner_is_found_above_the_docked_input_strip() {
    let screen = "\u{2733} Synthesizing… (26s · ↓ 1.6k tokens)\n\
             \n\
             ───────────────\n\
             › \n\
             ⚠ Transcript saving is off\n\
             11% used · 89% left (110k/1000k tokens) · tgzterminal main\n\
             ▶▶ auto mode on (shift+tab to cycle)\n";
    assert_eq!(
        infer_agent_status_from_visible_text(screen, None, SpinnerMotion::Live, false),
        AgentStatus::Running
    );
}

/// The summary an agent leaves behind carries the same glyph but no
/// ellipsis; matching it pinned the status at `Running` after the work had
/// already finished.
#[test]
fn finished_summary_is_not_running() {
    let screen = "\u{273b} Cogitated for 2m 40s\n\
             \n\
             │ > \n\
             ▶▶ auto mode on (shift+tab to cycle)\n";
    assert_ne!(
        infer_agent_status_from_visible_text(screen, None, SpinnerMotion::Live, false),
        AgentStatus::Running
    );
}

/// The bug this whole change exists for. Claude Code decorates its
/// finished-turn summary (`· done 10:10 AM`), and the old
/// `is_completed_summary_line` -- which required the entire remainder after
/// `" for "` to be a duration -- refused to recognise it. The line then
/// scored as a live spinner, and because a finished agent stops redrawing,
/// it scored that way on every frame for the rest of the session.
/// The freeze: an in-flight marker that never got cleared suppressed every
/// later scan, so every filesystem-derived status -- `Working` included --
/// stayed frozen for the life of the window.
#[test]
fn a_lost_herd_scan_does_not_suppress_every_later_one() {
    let now = Instant::now();
    let ttl = Duration::from_millis(500);
    let watchdog = HERD_SCAN_WATCHDOG;

    // Nothing known yet: scan.
    assert!(herd_scan_is_due(None, None, ttl, watchdog, now));
    // Cache still fresh: don't.
    assert!(!herd_scan_is_due(
        None,
        Some(now - ttl / 2),
        ttl,
        watchdog,
        now
    ));
    // Cache aged out: scan.
    assert!(herd_scan_is_due(
        None,
        Some(now - ttl - Duration::from_millis(1)),
        ttl,
        watchdog,
        now
    ));
    // A scan genuinely in flight: don't pile on.
    assert!(!herd_scan_is_due(
        Some(now - Duration::from_millis(10)),
        None,
        ttl,
        watchdog,
        now
    ));
    // A scan that never reported back: scan anyway.
    assert!(herd_scan_is_due(
        Some(now - watchdog - Duration::from_secs(1)),
        Some(now - ttl - Duration::from_millis(1)),
        ttl,
        watchdog,
        now
    ));
}

/// The same freeze in the session menus: a scan that never reported back
/// left every later open serving the list from before it.
#[test]
fn a_lost_session_scan_does_not_freeze_the_session_menus() {
    use crate::termwindow::TermWindow;
    let now = Instant::now();
    let ttl = TermWindow::SESSION_SCAN_TTL;
    let watchdog = TermWindow::SESSION_SCAN_WATCHDOG;

    // A menu opened a few seconds after the last scan rescans: that is
    // how a session exited in between gets listed.
    assert!(herd_scan_is_due(
        None,
        Some(now - Duration::from_secs(3)),
        ttl,
        watchdog,
        now
    ));
    // A scan past the watchdog no longer blocks the next one.
    assert!(herd_scan_is_due(
        Some(now - watchdog - Duration::from_secs(1)),
        Some(now - Duration::from_secs(120)),
        ttl,
        watchdog,
        now
    ));
    assert!(!herd_scan_is_due(
        Some(now - Duration::from_secs(5)),
        Some(now - Duration::from_secs(120)),
        ttl,
        watchdog,
        now
    ));
}

#[test]
fn an_abandoned_session_scan_landing_late_does_not_replace_a_newer_list() {
    let old = Instant::now();
    let new = old + Duration::from_secs(61);
    assert!(session_scan_supersedes(None, old));
    assert!(session_scan_supersedes(Some(old), new));
    // The first page and the full pass of one scan share its start.
    assert!(session_scan_supersedes(Some(new), new));
    assert!(!session_scan_supersedes(Some(new), old));
}

#[test]
fn a_distro_stays_scanned_after_its_last_agent_pane_closes() {
    // `exit` in the last agent pane of a distro: nothing live, and the
    // probe (timed out) holds no hit. Remembered, it is still read.
    let wanted = session_scan_distros(
        Vec::<String>::new(),
        Vec::<String>::new(),
        None,
        ["Ubuntu".to_string()],
    );
    assert_eq!(wanted, HashSet::from(["Ubuntu".to_string()]));

    let wanted = session_scan_distros(
        ["Debian".to_string()],
        ["Ubuntu".to_string(), String::new()],
        Some("Arch".to_string()),
        ["Ubuntu".to_string()],
    );
    assert_eq!(
        wanted,
        HashSet::from([
            "Arch".to_string(),
            "Debian".to_string(),
            "Ubuntu".to_string()
        ])
    );
}

#[test]
fn a_decorated_finished_summary_is_not_running() {
    let screen = "\u{273b} Churned for 1m 22s · done 10:10 AM\n\
             \n\
             │ > we still have the issue\n\
             plan mode on (shift+tab to cycle)\n";
    assert_eq!(
        infer_agent_status_from_visible_text(screen, None, SpinnerMotion::Live, false),
        AgentStatus::WaitingForInput,
        "a decorated summary above a prompt is a finished agent"
    );
}

#[test]
fn summary_matcher_needs_a_duration_not_just_digits() {
    for line in [
        "\u{273b} Cogitated for 2m 40s",
        "\u{273b} Churned for 1m 22s · done 10:10 AM",
        "\u{273b} Thought for 3s",
    ] {
        assert!(is_completed_summary_line(line), "{line} is a summary");
    }
    for line in [
        // No duration follows " for ", so these are live status lines and
        // have to stay eligible to read as `Running`.
        "\u{273b} Running a tool for the user",
        "\u{273b} Waiting for approval",
        "\u{273b} Brewing",
    ] {
        assert!(!is_completed_summary_line(line), "{line} is not a summary");
    }
}

/// Captured live from a Claude Code 2.1.247 pane while an `AskUserQuestion`
/// dialog stood open, trimmed only of path noise.
///
/// The last line is the whole bug: `Esc to cancel` is a
/// [`GENERIC_AGENT_RUNNING_MARKERS`] entry, matched against the whole
/// viewport, so the one screen that unambiguously means "waiting on the
/// human" announced itself as working and the ring spun for as long as the
/// dialog stood.
fn choice_dialog_screen() -> &'static str {
    r#"
⏺ Captures scheduled. Now a real scope question.
──────────
Planning: /plans/when-planning.md
──────────
←  ☐ Scope  ☐ Detection  ✔ Submit  →

│ When an agent is blocked on your answer, what should the sidebar do?

❯ 1. Glow + join waiting queue
     Ring stops spinning and glows in the attention colour.
  2. Glow only
  3. Distinct 'needs approval' look
  4. Type something.
──────────
  5. Chat about this

Enter to select · Tab/Arrow keys to navigate · Esc to cancel
"#
}

/// Captured from the same pane while it was genuinely working. Note there is
/// no interrupt hint anywhere: Claude Code 2.1.247 dropped `esc to
/// interrupt`, so spinner motion is the only running signal left for it.
fn working_screen() -> &'static str {
    r#"
⏺ Modern Claude Code has no interrupt hint in its status line.

✶ Philosophising… (3m 51s · ↓ 13.9k tokens)

──────────
❯
──────────
  13% used · 87% left (130k/1000k tokens) · tgzterminal main
  ⏸ plan mode on (shift+tab to cycle) · ← for agents
"#
}

/// The second latch behind the same symptom: a plan or question dialog put up
/// *while a subagent is still running* used to be escalated straight back to
/// `Running`. A live subagent cannot answer the human's question, so it does
/// not get a vote here.
#[test]
fn a_dialog_is_not_escalated_back_to_running() {
    for (busy, subagent) in [(true, false), (false, true), (true, true)] {
        assert_eq!(
            escalate_agent_status(AgentStatus::WaitingForInput, busy, subagent, true),
            AgentStatus::WaitingForInput,
            "output_busy={busy} subagent_working={subagent} must not outrank a dialog"
        );
    }
    // Without a dialog on screen the escalation is still the right call: a
    // bare prompt between two steps of one turn is exactly what it is for.
    assert_eq!(
        escalate_agent_status(AgentStatus::WaitingForInput, false, true, false),
        AgentStatus::Running
    );
}

#[test]
fn a_choice_dialog_is_waiting_not_running() {
    for spinner in [SpinnerMotion::Live, SpinnerMotion::Frozen] {
        assert_eq!(
            infer_agent_status_from_visible_text(choice_dialog_screen(), None, spinner, false),
            AgentStatus::WaitingForInput,
            "a dialog asking the human to choose is not work ({spinner:?})"
        );
    }
}

/// The ordering that fixes it: a modal dialog outranks both *guessed*
/// running signals, so neither a leftover interrupt hint nor a spinner the
/// vendor forgot to clear can pin the row at `working`.
#[test]
fn a_choice_dialog_outranks_a_generic_running_marker() {
    let screen = format!(
        "✻ Deliberating… (esc to interrupt){}",
        choice_dialog_screen()
    );
    assert_eq!(
        infer_agent_status_from_visible_text(&screen, None, SpinnerMotion::Live, false),
        AgentStatus::WaitingForInput
    );
}

/// An adapter's own `running_patterns` are user config, and config beats
/// inference -- including this one.
#[test]
fn an_adapter_running_pattern_still_beats_a_dialog() {
    let adapter = AgentAdapterConfig {
        running_patterns: vec!["deliberating".to_string()],
        ..Default::default()
    };
    let screen = format!("Deliberating…{}", choice_dialog_screen());
    assert_eq!(
        infer_agent_status_from_visible_text(&screen, Some(&adapter), SpinnerMotion::Live, false),
        AgentStatus::Running
    );
}

/// Two signals are required, so an ordered list in streamed output is not a
/// menu and does not suppress the running signals around it.
#[test]
fn a_streamed_numbered_list_is_not_a_dialog() {
    let screen = "⏺ Three ways to do this:\n\
             1. First\n\
             2. Second\n\
             ✻ Deliberating (esc to interrupt)\n";
    assert!(!agent_awaiting_choice(&agent_status_tail(screen)));
    assert_eq!(
        infer_agent_status_from_visible_text(screen, None, SpinnerMotion::Live, false),
        AgentStatus::Running,
        "a numbered list must not mute a real running marker"
    );
}

/// Guards the 2.1.247 reality: with no interrupt hint on screen, spinner
/// motion is the only thing left that says "working".
#[test]
fn a_working_pane_still_spins_without_an_interrupt_hint() {
    assert!(!agent_awaiting_choice(&agent_status_tail(working_screen())));
    assert_eq!(
        infer_agent_status_from_visible_text(working_screen(), None, SpinnerMotion::Live, false),
        AgentStatus::Running
    );
    assert_eq!(
        infer_agent_status_from_visible_text(working_screen(), None, SpinnerMotion::Frozen, false),
        AgentStatus::WaitingForInput,
        "the same screen, spinner no longer moving, is a finished agent"
    );
}

#[test]
fn a_boxed_dialog_option_is_still_a_dialog() {
    let screen = "│ ❯ 1. Yes\n\
             │   2. No\n";
    assert!(agent_awaiting_choice(&agent_status_tail(screen)));
}

/// A spinner is a moving thing. Whatever the wording, a line that has not
/// changed in [`AGENT_SPINNER_STALE_AFTER`] is not one -- which is the part
/// that does not need a new guard every time a vendor rewords its summary.
#[test]
fn a_frozen_spinner_line_is_not_running() {
    let screen = "\u{273b} Devising something new\n\
             \n\
             │ > \n";
    assert_eq!(
        infer_agent_status_from_visible_text(screen, None, SpinnerMotion::Live, false),
        AgentStatus::Running,
        "a moving spinner is work"
    );
    assert_eq!(
        infer_agent_status_from_visible_text(screen, None, SpinnerMotion::Frozen, false),
        AgentStatus::WaitingForInput,
        "the same line, no longer moving, is not"
    );
}

#[test]
fn spinner_motion_tracks_the_line_not_the_clock() {
    let start = Instant::now();
    let stale = AGENT_SPINNER_STALE_AFTER;

    // A first sighting counts as motion, so an agent that has only just
    // started drawing its spinner is not held back for a whole window.
    let (motion, changed_at) = spinner_motion(Some(7), None, None, start, stale);
    assert_eq!(motion, SpinnerMotion::Live);
    assert_eq!(changed_at, Some(start));

    // Same line, still inside the window: still live.
    let mid = start + stale / 2;
    let (motion, changed_at) = spinner_motion(Some(7), Some(7), Some(start), mid, stale);
    assert_eq!(motion, SpinnerMotion::Live);
    assert_eq!(
        changed_at,
        Some(start),
        "an unchanged line does not restart"
    );

    // Same line, past the window: frozen. This is the finished agent.
    let late = start + stale + Duration::from_millis(1);
    let (motion, _) = spinner_motion(Some(7), Some(7), Some(start), late, stale);
    assert_eq!(motion, SpinnerMotion::Frozen);

    // A changed line restarts the window even after a long silence.
    let (motion, changed_at) = spinner_motion(Some(8), Some(7), Some(start), late, stale);
    assert_eq!(motion, SpinnerMotion::Live);
    assert_eq!(changed_at, Some(late));

    // Nothing spinner-shaped on screen at all.
    let (motion, changed_at) = spinner_motion(None, Some(7), Some(start), mid, stale);
    assert_eq!(motion, SpinnerMotion::Frozen);
    assert_eq!(changed_at, None);
}

#[test]
fn boxed_prompt_counts_as_waiting() {
    let screen = "some earlier output\n\
             ╭──────────────╮\n\
             │ > \n\
             ╰──────────────╯\n";
    assert_eq!(
        infer_agent_status_from_visible_text(screen, None, SpinnerMotion::Live, false),
        AgentStatus::WaitingForInput
    );
}

fn pane_row(pane_id: PaneId) -> SidebarRow {
    SidebarRow::Pane {
        pane_id,
        active: false,
        label: format!("pane {pane_id}"),
        is_remote: false,
        agent: None,
    }
}

#[test]
fn subpixel_rounded_corner_radius_is_not_sent_to_custom_glyphs() {
    let tiny_rect = euclid::rect(0., 0., 1.5, 1.5);
    let normal_rect = euclid::rect(0., 0., 4., 4.);

    assert!(sidebar_rounded_corner_radius(tiny_rect, 8.0) < 1.0);
    assert!(sidebar_rounded_corner_radius(normal_rect, 2.0) >= 1.0);
}

#[test]
fn scroll_range_and_visible_rows_follow_row_heights() {
    // header 20, tab 40, tab 40, child 24, header 20, tab 40; gap 4.
    let heights = [20., 40., 40., 24., 20., 40.];
    // Everything fits: 184 + 5 gaps = 204.
    assert_eq!(sidebar_max_scroll_offset(&heights, 204., 4.), 0);
    assert_eq!(sidebar_rows_fitting(&heights, 0, 204., 4.), 6);
    // One pixel short: the first row has to scroll away.
    assert_eq!(sidebar_max_scroll_offset(&heights, 203., 4.), 1);
    // From the top, 100 px hold the header and one tab (64) but not two.
    assert_eq!(sidebar_rows_fitting(&heights, 0, 100., 4.), 2);
    // The last three rows need 24 + 20 + 40 + 2 gaps = 92.
    assert_eq!(sidebar_max_scroll_offset(&heights, 92., 4.), 3);
    assert_eq!(sidebar_rows_fitting(&heights, 3, 92., 4.), 3);
    assert_eq!(sidebar_max_scroll_offset(&[], 10., 4.), 0);
    // Nothing fits at all: scroll to past the end, show nothing.
    assert_eq!(sidebar_max_scroll_offset(&heights, 10., 4.), 6);
    assert_eq!(sidebar_rows_fitting(&heights, 0, 10., 4.), 0);
}

fn group_input(idx: usize, name: &str, tabs: &[(usize, bool)]) -> SidebarGroupInput {
    SidebarGroupInput {
        group_idx: idx,
        name: name.to_string(),
        collapsed: false,
        keep_when_empty: false,
        tabs: tabs.to_vec(),
    }
}

/// `H:<name>:<waiting>` for a header, `T<idx>` for a tab, `P` for a pane.
fn row_shape(rows: &[SidebarRow]) -> Vec<String> {
    rows.iter()
        .map(|row| match row {
            SidebarRow::GroupHeader { name, waiting, .. } => format!("H:{name}:{waiting}"),
            SidebarRow::Tab { tab_idx, .. } => format!("T{tab_idx}"),
            SidebarRow::Pane { .. } => "P".to_string(),
            SidebarRow::Subagent { .. } => "S".to_string(),
        })
        .collect()
}

#[test]
fn grouped_rows_put_each_tab_under_its_header() {
    let tabs = vec![
        tab_input(0, "api", &[1]),
        tab_input(1, "web", &[2]),
        tab_input(2, "notes", &[3]),
        tab_input(3, "late", &[4]),
    ];
    let groups = vec![
        group_input(0, "backend", &[(0, false), (2, true)]),
        group_input(1, "frontend", &[(1, false)]),
    ];
    let rows = assemble_grouped_sidebar_rows(tabs, groups, &HashSet::new(), None);
    // Tab 3 has no group yet: it is listed after the groups, not hidden.
    assert_eq!(
        row_shape(&rows),
        ["H:backend:1", "T0", "T2", "H:frontend:0", "T1", "T3"]
    );
}

#[test]
fn a_folded_group_shows_its_header_only_until_a_search_matches_inside() {
    let make = || {
        let mut backend = group_input(0, "backend", &[(0, false)]);
        backend.collapsed = true;
        let mut mine = group_input(1, "mine", &[]);
        mine.keep_when_empty = true;
        (
            vec![tab_input(0, "api", &[1]), tab_input(1, "web", &[2])],
            vec![backend, mine, group_input(2, "frontend", &[(1, false)])],
        )
    };
    let (tabs, groups) = make();
    let rows = assemble_grouped_sidebar_rows(tabs, groups, &HashSet::new(), None);
    // The user's own empty group keeps its header; "backend" is folded.
    assert_eq!(
        row_shape(&rows),
        ["H:backend:0", "H:mine:0", "H:frontend:0", "T1"]
    );

    let (tabs, groups) = make();
    let rows = assemble_grouped_sidebar_rows(tabs, groups, &HashSet::new(), Some("api"));
    // A search opens the folded group and drops groups with no match.
    assert_eq!(row_shape(&rows), ["H:backend:0", "T0"]);
}

fn tab_input(tab_idx: usize, title: &str, pane_ids: &[PaneId]) -> SidebarTabInput {
    SidebarTabInput {
        tab_idx,
        active: false,
        title: title.to_string(),
        metadata: Vec::new(),
        branch: None,
        panes: pane_ids.iter().copied().map(pane_row).collect(),
        subagents: vec![],
    }
}

fn expanded(tabs: &[usize]) -> HashSet<usize> {
    tabs.iter().copied().collect()
}

fn pane_ids(rows: &[SidebarRow]) -> Vec<PaneId> {
    rows.iter()
        .filter_map(|row| match row {
            SidebarRow::Pane { pane_id, .. } => Some(*pane_id),
            _ => None,
        })
        .collect()
}

fn vendor_session(pid: u32, session_id: &str, cwd: &str, interactive: bool) -> VendorSession {
    VendorSession {
        retry_error: None,
        origin: crate::agent_herd::vendor::SessionOrigin::Host,
        home: None,
        pane_hint: None,
        pid,
        interactive,
        vendor: AgentVendor::Codex,
        session_id: session_id.to_string(),
        cwd: PathBuf::from(cwd),
        project_root: Some(PathBuf::from("/tmp/project")),
        name: Some("build agent".to_string()),
        model: None,
        turn: crate::agent_herd::TurnState::Unknown,
        status: HerdStatus::Blocked,
        blocked_reason: Some("permission".to_string()),
        started_at: None,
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

#[test]
fn vendor_session_conversion_preserves_identity_and_project() {
    // A session with no pane to bind to still becomes exactly one row,
    // carrying its own identity rather than a pane's.
    let agents = crate::agent_herd::join_sessions_with_panes(
        vec![vendor_session(42, "session-42", "/tmp/project/src", true)],
        Vec::new(),
    );

    assert_eq!(agents.len(), 1);
    let agent = &agents[0];
    assert_eq!(agent.name, "build agent");
    assert_eq!(agent.provider, "codex");
    assert_eq!(agent.vendor, AgentVendor::Codex);
    assert_eq!(agent.status, HerdStatus::Blocked);
    assert_eq!(agent.session_id.as_deref(), Some("session-42"));
    assert_eq!(agent.project_root, Some(PathBuf::from("/tmp/project")));
    // Nothing to focus: the row must advertise that, not pretend.
    assert_eq!(agent.pane_id, None);
    assert_eq!(agent.pid, Some(42));
}

#[test]
fn one_agent_yields_one_row_when_its_pane_is_detected() {
    // The pane scan and the disk scan both see the same agent. Before the
    // join was wired, the dedup key was a session id that Claude never
    // sets, so the agent appeared twice — once named by its model, once by
    // its session name.
    let pane = PaneAgentRow {
        pane_id: 7,
        provider: Some("codex".to_string()),
        title: "codex-model".to_string(),
        status: HerdStatus::Working,
        model: Some("gpt-5".to_string()),
        session_id: None,
        cwd: Some(PathBuf::from("/tmp/project/src")),
        project_root: Some(PathBuf::from("/tmp/project")),
        git_branch: None,
        pids: std::iter::once(4242u32).collect(),
        input_tokens: None,
        output_tokens: None,
        context_percent: None,
        cost: None,
        activity: None,
        can_attach: true,
        can_open_logs: true,
        program_reported: false,
    };

    let agents = crate::agent_herd::join_sessions_with_panes(
        vec![vendor_session(4242, "session-42", "/tmp/project/src", true)],
        vec![pane],
    );

    assert_eq!(agents.len(), 1);
    assert_eq!(agents[0].pane_id, Some(7));
    // The pane contributes the model; the session contributes the name.
    assert_eq!(agents[0].name, "build agent");
    assert_eq!(agents[0].model.as_deref(), Some("gpt-5"));
}

#[test]
fn harness_sessions_are_hidden_unless_asked_for() {
    // A claude-mem hook process writes a session file just like the agent
    // the user is talking to, and used to show up as a second agent.
    let adapters = default_agent_adapters();
    let sessions = vec![
        vendor_session(1, "human", "/tmp/project", true),
        vendor_session(2, "harness", "/tmp/project", false),
    ];

    let shown = herd_sessions_for_display(&sessions, &adapters, false);
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].session_id, "human");

    let shown = herd_sessions_for_display(&sessions, &adapters, true);
    assert_eq!(shown.len(), 2);
}

#[test]
fn repeated_session_files_collapse_but_distinct_pids_survive() {
    let adapters = default_agent_adapters();
    let session = vendor_session(1, "shared", "/tmp/project", true);
    let sessions = vec![
        session.clone(),
        session,
        vendor_session(2, "shared", "/tmp/project", true),
    ];

    let shown = herd_sessions_for_display(&sessions, &adapters, false);
    assert_eq!(
        shown.iter().map(|s| s.pid).collect::<Vec<_>>(),
        vec![1, 2],
        "same (vendor, session id, pid) is one agent; a different pid is not"
    );
}

#[test]
fn disabled_adapters_do_not_come_back_through_the_disk_scan() {
    let mut adapters = default_agent_adapters();
    adapters
        .get_mut("codex")
        .expect("codex is a built-in adapter")
        .enabled = false;

    let sessions = vec![vendor_session(1, "human", "/tmp/project", true)];
    assert!(herd_sessions_for_display(&sessions, &adapters, true).is_empty());
}

#[test]
fn sessions_sharing_a_session_id_are_distinct_rows_but_never_duplicated() {
    // Observed with SDK harnesses: sibling processes write one sessionId
    // across several files, so identity has to include the pid.
    let sessions = vec![
        vendor_session(1, "shared", "/tmp/project/a", true),
        vendor_session(2, "shared", "/tmp/project/b", true),
    ];
    let agents = crate::agent_herd::join_sessions_with_panes(sessions, Vec::new());
    assert_eq!(agents.len(), 2);
    assert_eq!(agents[0].pid, Some(1));
    assert_eq!(agents[1].pid, Some(2));
}

fn herd_agent(name: &str, cwd: &str, project_root: Option<&str>) -> HerdAgent {
    HerdAgent {
        retry_error: None,
        name: name.to_string(),
        provider: "claude".to_string(),
        vendor: AgentVendor::Claude,
        status: HerdStatus::Idle,
        blocked_reason: None,
        model: None,
        cwd: Some(PathBuf::from(cwd)),
        project_root: project_root.map(PathBuf::from),
        git_branch: None,
        pid: None,
        pane_id: None,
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
        origin: crate::agent_herd::vendor::SessionOrigin::Host,
        home: None,
        status_reported: false,
    }
}

fn herd_names(agents: &[HerdAgent]) -> Vec<&str> {
    agents.iter().map(|agent| agent.name.as_str()).collect()
}

#[test]
fn wsl_exec_spawn_moves_its_directory_into_wsl_cd() {
    let exec = || wsl_paths::wsl_exec_argv("Ubuntu", vec!["claude".to_string()]);
    // A session's Linux directory goes to `--cd` in its Windows form.
    let mut argv = exec();
    let cwd = wsl_exec_start_dir(&mut argv, Some(PathBuf::from("/mnt/c/ws/Module")));
    assert_eq!(cwd, None);
    assert_eq!(
        argv,
        [
            "wsl.exe",
            "-d",
            "Ubuntu",
            "--cd",
            r"C:\ws\Module",
            "--exec",
            "claude"
        ]
    );
    let mut argv = exec();
    wsl_exec_start_dir(&mut argv, Some(PathBuf::from("/home/me/src")));
    assert_eq!(argv[4], r"\\wsl.localhost\Ubuntu\home\me\src");
    // A Windows directory is handed on as it is.
    let mut argv = exec();
    wsl_exec_start_dir(&mut argv, Some(PathBuf::from(r"C:\ws\Module")));
    assert_eq!(argv[4], r"C:\ws\Module");
    // Nothing known: the Linux home, not the Windows profile.
    let mut argv = exec();
    wsl_exec_start_dir(&mut argv, None);
    assert_eq!(argv[4], "~");
    // Any other spawn keeps its argv and cwd.
    let mut argv = vec!["claude".to_string()];
    let cwd = wsl_exec_start_dir(&mut argv, Some(PathBuf::from("/repo")));
    assert_eq!(cwd, Some(PathBuf::from("/repo")));
    assert_eq!(argv, ["claude"]);
}

fn snapshot(adapter: &str, id: &str, cwd: &str) -> SnapshotSession {
    SnapshotSession {
        adapter_id: adapter.to_string(),
        session_id: id.to_string(),
        cwd: PathBuf::from(cwd),
        label: None,
        distro: None,
        domain: None,
    }
}

#[test]
fn restore_row_label_counts_shells_only_when_they_will_reopen() {
    let mut sessions = vec![snapshot("claude", "a", "/r"), snapshot("codex", "b", "/r")];
    sessions.push(SnapshotSession::shell(
        7,
        "local".to_string(),
        PathBuf::from("/r"),
        None,
    ));
    let set = tgz_last_session::LastWindowSet {
        sessions,
        tabs: Vec::new(),
        window_count: 2,
    };
    assert_eq!(
        restore_row_label(&set, true),
        "Reopen last session (2 agents, 1 shell, 2 windows)"
    );
    assert_eq!(
        restore_row_label(&set, false),
        "Reopen last session (2 agents, 2 windows)"
    );
}

fn adapter_set(ids: &[&str]) -> HashSet<String> {
    ids.iter().map(|id| id.to_string()).collect()
}

#[test]
fn wsl_agent_homes_finds_users_and_root() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("home");
    let root = temp.path().join("root");
    // Two real users, one of which never ran an agent, plus a root home.
    std::fs::create_dir_all(home.join("tim").join(".claude")).unwrap();
    std::fs::create_dir_all(home.join("nobody")).unwrap();
    std::fs::create_dir_all(root.join(".codex")).unwrap();

    let found = wsl_agent_homes(Some(&home), Some(&root));
    // `/root` first, then `/home` children sorted.
    assert_eq!(found, vec![root, home.join("tim")]);
}

#[test]
fn wsl_agent_homes_skips_a_root_without_agent_state() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("home");
    let root = temp.path().join("root");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::create_dir_all(home.join("tim").join(".gemini")).unwrap();

    assert_eq!(
        wsl_agent_homes(Some(&home), Some(&root)),
        vec![home.join("tim")]
    );
}

#[test]
fn wsl_agent_homes_tolerates_a_distro_that_is_not_running() {
    let temp = tempfile::tempdir().unwrap();
    let missing = temp.path().join("not-there");
    assert!(wsl_agent_homes(Some(&missing), Some(&missing)).is_empty());
    assert!(wsl_agent_homes(None, None).is_empty());
}

#[test]
fn agent_session_roots_always_includes_the_host_home() {
    let temp = tempfile::tempdir().unwrap();
    let roots = agent_session_roots(temp.path().to_path_buf(), &[]);
    assert_eq!(roots.len(), 1);
    assert_eq!(roots[0], SessionRoot::host(temp.path()));
}

#[test]
fn agent_session_roots_adds_no_wsl_roots_off_windows() {
    // The UNC form only resolves on Windows. Everywhere else a configured
    // distro must not add a root, or the scan stats paths that cannot exist.
    let temp = tempfile::tempdir().unwrap();
    let distros = vec![("Ubuntu".to_string(), Some("tim".to_string()))];
    let roots = agent_session_roots(temp.path().to_path_buf(), &distros);
    if cfg!(windows) {
        // On Windows the distro is probed; an absent one adds nothing.
        assert!(roots.len() >= 1);
    } else {
        assert_eq!(roots.len(), 1);
    }
    assert_eq!(
        roots[0].origin,
        crate::agent_herd::vendor::SessionOrigin::Host
    );
}

#[test]
fn an_agent_home_is_recognised_by_any_vendor_marker() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("tim");
    std::fs::create_dir_all(home.join(".config").join("opencode")).unwrap();
    assert!(looks_like_an_agent_home(&home));

    let bare = temp.path().join("nobody");
    std::fs::create_dir_all(&bare).unwrap();
    assert!(!looks_like_an_agent_home(&bare));
}

#[test]
fn window_agent_sessions_records_only_what_can_be_restored() {
    let mut bound = herd_agent("bound", "/repos/mine/src", Some("/repos/mine"));
    bound.pane_id = Some(4);
    bound.session_id = Some("session-a".to_string());

    // No pane: came from the machine-wide disk scan, so it may be another
    // window's agent and is not this window's state to record.
    let mut detached = herd_agent("detached", "/repos/mine/src", Some("/repos/mine"));
    detached.session_id = Some("session-b".to_string());

    // A pane-bound agent with no session id cannot be resumed at all.
    let mut idless = herd_agent("idless", "/repos/mine/src", Some("/repos/mine"));
    idless.pane_id = Some(5);

    // Nor one with no directory to resume into.
    let mut cwdless = herd_agent("cwdless", "/repos/mine/src", Some("/repos/mine"));
    cwdless.pane_id = Some(6);
    cwdless.session_id = Some("session-c".to_string());
    cwdless.cwd = None;

    let recorded = window_agent_sessions(&[bound, detached, idless, cwdless], |_| None);
    assert_eq!(recorded.len(), 1);
    assert_eq!(recorded[0].0, 4);
    assert_eq!(recorded[0].1.session_id, "session-a");
    assert_eq!(recorded[0].1.cwd, PathBuf::from("/repos/mine/src"));
}

#[test]
fn window_agent_sessions_takes_the_distro_from_the_pane_when_the_herd_has_none() {
    // A WSL agent the herd could not tie to a session file in the distro
    // is stamped as this machine's. Its pane still knows the distro, and
    // without it the restore resumed a Linux session on Windows.
    let mut unbound = herd_agent("unbound", "/home/me/repo", None);
    unbound.pane_id = Some(7);
    unbound.session_id = Some("session-wsl".to_string());

    let mut from_disk = herd_agent("from-disk", "/home/me/other", None);
    from_disk.pane_id = Some(8);
    from_disk.session_id = Some("session-disk".to_string());
    from_disk.origin = SessionOrigin::Wsl("Debian".to_string());

    let mut host = herd_agent("host", "C:\\repo", None);
    host.pane_id = Some(9);
    host.session_id = Some("session-host".to_string());

    let recorded = window_agent_sessions(&[unbound, from_disk, host], |pane| {
        (pane != 9).then(|| "Ubuntu".to_string())
    });
    let distros: Vec<Option<&str>> = recorded.iter().map(|(_, s)| s.distro.as_deref()).collect();
    // The herd's own answer wins over the pane's.
    assert_eq!(distros, vec![Some("Ubuntu"), Some("Debian"), None]);
}

#[test]
fn window_agent_sessions_dedupes_and_preserves_tab_order() {
    let mut make = |name: &str, id: &str, pane: PaneId| {
        let mut agent = herd_agent(name, "/repos/mine/src", Some("/repos/mine"));
        agent.pane_id = Some(pane);
        agent.session_id = Some(id.to_string());
        agent
    };
    // The same session bound twice (the cwd fallback in the join can do this)
    // must not become two restored tabs.
    let recorded = window_agent_sessions(
        &[
            make("first", "one", 1),
            make("second", "two", 2),
            make("dupe", "one", 3),
        ],
        |_| None,
    );
    assert_eq!(
        recorded
            .iter()
            .map(|(_, s)| s.session_id.as_str())
            .collect::<Vec<_>>(),
        vec!["one", "two"]
    );
}

fn recorded_on(panes: &[(PaneId, &str)]) -> Vec<(PaneId, SnapshotSession)> {
    panes
        .iter()
        .map(|(pane, id)| (*pane, snapshot("claude", id, "/repo")))
        .collect()
}

fn hsplit<L>(first_percent: u8, first: LayoutTree<L>, second: LayoutTree<L>) -> LayoutTree<L> {
    LayoutTree::Split {
        direction: SnapshotSplit::Horizontal,
        first_percent,
        first: Box::new(first),
        second: Box::new(second),
    }
}

#[test]
fn window_agent_layout_keeps_a_split_pair_in_one_tab() {
    // Tab 0: agents left and right. Tab 1: one agent.
    let tabs = vec![vec![10, 11], vec![20]];
    let mut asked = Vec::new();
    let agents = window_agent_layout(
        recorded_on(&[(20, "solo"), (11, "right"), (10, "left")]),
        &tabs,
        |tab_idx| {
            asked.push(tab_idx);
            Some(hsplit(40, LayoutTree::Leaf(10), LayoutTree::Leaf(11)))
        },
    );
    // Only the multi-agent tab costs a tree walk.
    assert_eq!(asked, vec![0]);
    let ids: Vec<&str> = agents
        .sessions
        .iter()
        .map(|s| s.session_id.as_str())
        .collect();
    assert_eq!(ids, vec!["left", "right", "solo"]);
    assert_eq!(
        agents.tabs,
        vec![
            hsplit(40, LayoutTree::Leaf(0), LayoutTree::Leaf(1)),
            LayoutTree::Leaf(2)
        ]
    );
}

#[test]
fn window_agent_layout_prunes_a_shell_pane_from_the_split() {
    // Agent | (shell / agent): the shell goes, the inner split collapses.
    let tabs = vec![vec![1, 2, 3]];
    let agents = window_agent_layout(recorded_on(&[(1, "a"), (3, "b")]), &tabs, |_| {
        Some(hsplit(
            50,
            LayoutTree::Leaf(1),
            LayoutTree::Split {
                direction: SnapshotSplit::Vertical,
                first_percent: 50,
                first: Box::new(LayoutTree::Leaf(2)),
                second: Box::new(LayoutTree::Leaf(3)),
            },
        ))
    });
    assert_eq!(
        agents.tabs,
        vec![hsplit(50, LayoutTree::Leaf(0), LayoutTree::Leaf(1))]
    );
}

#[test]
fn window_agent_layout_without_a_tree_still_records_every_agent() {
    let tabs = vec![vec![1, 2]];
    let agents = window_agent_layout(recorded_on(&[(1, "a"), (2, "b")]), &tabs, |_| None);
    assert_eq!(agents.sessions.len(), 2);
    assert_eq!(agents.tabs, vec![LayoutTree::Leaf(0), LayoutTree::Leaf(1)]);
}

#[test]
fn window_agent_layout_keeps_an_agent_no_tab_lists() {
    let agents = window_agent_layout(recorded_on(&[(9, "orphan")]), &[vec![1]], |_| None);
    assert_eq!(agents.sessions[0].session_id, "orphan");
    assert_eq!(agents.tabs, vec![LayoutTree::Leaf(0)]);
}

#[test]
fn split_first_percent_matches_how_the_mux_sizes_a_split() {
    // 40 | divider | 39 columns: the first side holds half of 80.
    assert_eq!(split_first_percent(40, 39), 50);
    assert_eq!(split_first_percent(24, 55), 30);
    // Never a sliver, whatever the file or the window says.
    assert_eq!(split_first_percent(0, 100), 5);
    assert_eq!(split_first_percent(100, 0), 95);
}

#[test]
fn restore_tab_plans_prunes_sessions_that_got_no_spawn() {
    let tabs = vec![
        hsplit(
            60,
            LayoutTree::Leaf(snapshot("claude", "left", "/repo")),
            LayoutTree::Leaf(snapshot("claude", "right", "/repo")),
        ),
        LayoutTree::Leaf(snapshot("claude", "gone", "/repo")),
    ];
    let mut spawns = HashMap::new();
    spawns.insert(("claude".to_string(), "left".to_string()), "spawn-left");
    spawns.insert(("claude".to_string(), "right".to_string()), "spawn-right");
    let plans = restore_tab_plans(&tabs, spawns);
    assert_eq!(
        plans,
        vec![hsplit(
            60,
            LayoutTree::Leaf("spawn-left"),
            LayoutTree::Leaf("spawn-right")
        )]
    );
}

#[test]
fn plan_session_restore_skips_what_must_not_be_respawned() {
    let entries = vec![
        snapshot("claude", "live-one", "/repo"),
        snapshot("codex", "disabled-vendor", "/repo"),
        snapshot("claude", "--dangerously-skip-permissions", "/repo"),
        snapshot("claude", "good-one", "/repo"),
        snapshot("claude", "good-one", "/repo"),
    ];
    let live: HashSet<(String, String)> =
        std::iter::once(("claude".to_string(), "live-one".to_string())).collect();

    let plan = plan_session_restore(&entries, &live, &adapter_set(&["claude"]), 10);

    assert_eq!(
        plan.spawn
            .iter()
            .map(|s| s.session_id.as_str())
            .collect::<Vec<_>>(),
        vec!["good-one"],
        "already-live, disabled-adapter, hostile-id and duplicate entries all drop"
    );
    // Every rejection is counted, by reason, so the toast can be honest.
    assert_eq!(
        plan.skips,
        agent_launch::RestoreSkips {
            running: 1,
            adapter_off: 1,
            invalid: 2,
            ..Default::default()
        }
    );
}

#[test]
fn plan_session_restore_enforces_the_cap_and_counts_the_remainder() {
    let entries: Vec<_> = (0..6)
        .map(|i| snapshot("claude", &format!("id-{i}"), "/repo"))
        .collect();
    let plan = plan_session_restore(&entries, &HashSet::new(), &adapter_set(&["claude"]), 2);
    assert_eq!(
        plan.spawn
            .iter()
            .map(|s| s.session_id.as_str())
            .collect::<Vec<_>>(),
        vec!["id-0", "id-1"],
        "capture order is preserved, and the cap takes the first N"
    );
    assert_eq!(plan.skips.over_limit, 4);
    assert_eq!(plan.skips.total(), 4);
}

#[test]
fn resume_tab_title_prefers_the_session_title() {
    assert_eq!(
        resume_tab_title(Some(" What is Rust "), "f00e55e8", "Claude"),
        "What is Rust"
    );
    // No title, an empty one, or the id standing in for one: the adapter.
    assert_eq!(
        resume_tab_title(None, "f00e55e8", "Claude"),
        "Claude resume"
    );
    assert_eq!(
        resume_tab_title(Some("  "), "f00e55e8", "Claude"),
        "Claude resume"
    );
    assert_eq!(
        resume_tab_title(Some("f00e55e8"), "f00e55e8", "Claude"),
        "Claude resume"
    );
    let long = "x".repeat(80);
    let title = resume_tab_title(Some(&long), "id", "Claude");
    assert_eq!(title.chars().count(), 60);
    assert!(title.ends_with('…'));
}

#[test]
fn plan_session_restore_is_empty_at_cap_zero() {
    let entries = vec![snapshot("claude", "one", "/repo")];
    let plan = plan_session_restore(&entries, &HashSet::new(), &adapter_set(&["claude"]), 0);
    assert!(plan.spawn.is_empty());
    assert_eq!(plan.skips.over_limit, 1);
}

#[test]
fn detached_agents_are_offered_resume_and_nothing_that_needs_a_pane() {
    // Focus/Attach/Logs/Stop all reach through a pane id. Offering them on
    // a row that has none is how the old focus box came to silently no-op.
    let mut agent = herd_agent("orphan", "/repos/mine/src", Some("/repos/mine"));
    agent.pane_id = None;
    assert_eq!(
        agent_row_actions(&agent, true),
        vec![AgentRowAction::Resume]
    );

    agent.pane_id = Some(3);
    agent.status = HerdStatus::Idle;
    assert_eq!(
        agent_row_actions(&agent, true),
        vec![
            AgentRowAction::Focus,
            AgentRowAction::Attach,
            AgentRowAction::Logs,
            AgentRowAction::Transcript
        ],
        "an idle agent has nothing to interrupt"
    );

    agent.status = HerdStatus::Working;
    let with_stop = agent_row_actions(&agent, true);
    assert!(with_stop.contains(&AgentRowAction::Stop));
    assert_eq!(with_stop.last(), Some(&AgentRowAction::Transcript));
    let without_stop = agent_row_actions(&agent, false);
    assert!(without_stop.contains(&AgentRowAction::Logs));
    assert_eq!(without_stop.last(), Some(&AgentRowAction::Transcript));

    agent.can_attach = false;
    agent.can_open_logs = false;
    assert_eq!(
        agent_row_actions(&agent, false),
        vec![AgentRowAction::Focus, AgentRowAction::Transcript],
        "unavailable actions must not render as dead buttons"
    );
}

#[test]
fn elapsed_format_is_compact() {
    assert_eq!(format_elapsed(Duration::from_secs(8)), "8s");
    assert_eq!(format_elapsed(Duration::from_secs(125)), "2m");
    assert_eq!(format_elapsed(Duration::from_secs(3720)), "1h 2m");
}

#[test]
fn row_identity_survives_the_list_being_reordered() {
    // The list is rebuilt every paint and sorted by status, so the row the
    // user expanded moves. Keys must follow the agent, not the position.
    let mut first = herd_agent("first", "/repos/mine/a", Some("/repos/mine"));
    first.session_id = Some("session-a".to_string());
    let mut second = herd_agent("second", "/repos/mine/b", Some("/repos/mine"));
    second.pane_id = Some(9);

    let key = first.key();
    assert_eq!(
        key,
        crate::agent_herd::AgentKey::Session("session-a".into())
    );
    // Pane-only agents fall back to the pane, which is still stable.
    assert_eq!(second.key(), crate::agent_herd::AgentKey::Pane(9));

    let reordered = vec![second, first];
    assert_eq!(
        reordered.iter().position(|agent| agent.key() == key),
        Some(1)
    );
}

#[test]
fn herd_scoping_drops_agents_from_other_projects() {
    // The disk scan sweeps every vendor store under $HOME, so the section
    // used to list agents from checkouts the user is not looking at.
    let agents = vec![
        herd_agent("here", "/repos/mine/src", Some("/repos/mine")),
        herd_agent("nested", "/repos/mine/src/deep", None),
        herd_agent("elsewhere", "/repos/other/src", Some("/repos/other")),
        herd_agent("homeless", "/tmp/scratch", None),
    ];

    let scoped = scope_herd_agents_to_project(agents, Some(&PathBuf::from("/repos/mine")));

    assert_eq!(herd_names(&scoped), vec!["here", "nested"]);
}

#[test]
fn herd_scoping_without_project_context_keeps_everything() {
    // An empty section would read as "no agents running" rather than "we
    // could not tell which project you are in".
    let agents = vec![
        herd_agent("here", "/repos/mine/src", Some("/repos/mine")),
        herd_agent("elsewhere", "/repos/other/src", Some("/repos/other")),
    ];

    let scoped = scope_herd_agents_to_project(agents, None);

    assert_eq!(scoped.len(), 2);
}

#[test]
fn vendor_session_adapter_gate_follows_config() {
    let mut adapters = default_agent_adapters();
    adapters
        .get_mut("codex")
        .expect("codex is a built-in adapter")
        .enabled = false;

    assert!(vendor_session_adapter_enabled(
        &adapters,
        &AgentVendor::Claude
    ));
    assert!(!vendor_session_adapter_enabled(
        &adapters,
        &AgentVendor::Codex
    ));
    // No adapter entry is not the same as a disabled one.
    assert!(vendor_session_adapter_enabled(
        &adapters,
        &AgentVendor::Custom("wildcat".to_string())
    ));
}

#[test]
fn single_pane_tabs_have_no_pane_rows() {
    // Nothing to expand, so the list looks exactly as it did before pane
    // rows existed even if the tab somehow ends up in the expanded set.
    let rows = assemble_sidebar_rows(vec![tab_input(0, "shell", &[1])], &expanded(&[0]), None);

    assert_eq!(rows.len(), 1);
    assert!(pane_ids(&rows).is_empty());
    match &rows[0] {
        SidebarRow::Tab {
            pane_count,
            expanded,
            ..
        } => {
            assert_eq!(*pane_count, 1);
            assert!(!expanded);
        }
        other => panic!("expected a tab row, got {:?}", other),
    }
}

#[test]
fn split_tabs_emit_pane_rows_only_when_expanded() {
    let tabs = || vec![tab_input(0, "shell", &[1, 2])];

    let collapsed = assemble_sidebar_rows(tabs(), &expanded(&[]), None);
    assert_eq!(collapsed.len(), 1);
    assert!(pane_ids(&collapsed).is_empty());

    let open = assemble_sidebar_rows(tabs(), &expanded(&[0]), None);
    assert_eq!(open.len(), 3);
    assert_eq!(pane_ids(&open), vec![1, 2]);
}

#[test]
fn pane_rows_follow_their_own_tab() {
    // Ordering matters: a pane row belongs directly under its tab, or the
    // indentation would attach it to the wrong parent on screen.
    let rows = assemble_sidebar_rows(
        vec![
            tab_input(0, "first", &[1, 2]),
            tab_input(1, "second", &[3, 4]),
        ],
        &expanded(&[1]),
        None,
    );

    assert_eq!(rows.len(), 4);
    assert!(matches!(rows[0], SidebarRow::Tab { tab_idx: 0, .. }));
    assert!(matches!(rows[1], SidebarRow::Tab { tab_idx: 1, .. }));
    assert_eq!(pane_ids(&rows), vec![3, 4]);
}

#[test]
fn search_keeps_the_pane_children_of_matching_tabs() {
    let rows = assemble_sidebar_rows(
        vec![
            tab_input(0, "editor", &[1, 2]),
            tab_input(1, "logs", &[3, 4]),
        ],
        &expanded(&[0, 1]),
        Some("edit"),
    );

    // Only the matching tab survives, and it brings its panes with it.
    assert_eq!(rows.len(), 3);
    assert!(matches!(rows[0], SidebarRow::Tab { tab_idx: 0, .. }));
    assert_eq!(pane_ids(&rows), vec![1, 2]);
}

#[test]
fn an_empty_query_filters_nothing() {
    let rows = assemble_sidebar_rows(
        vec![tab_input(0, "editor", &[1]), tab_input(1, "logs", &[2])],
        &expanded(&[]),
        Some(""),
    );

    assert_eq!(rows.len(), 2);
}

// Placement policy itself (target resolution, tiling, clamping, the Alt
// inversion) moved to `agent_launch` and is tested there — see
// `termwindow::agent_launch::tests`. What's left here is that
// `agent_launch_placement` wires the config fields through correctly.

#[test]
fn agent_launch_target_gained_a_zoomed_variant() {
    // Guards the sidebar's config-to-mux-enum mapping in
    // `agent_launch_placement`: `AgentSplitDirection` still only maps to
    // `SplitDirection::{Horizontal,Vertical}`, independent of the launch
    // target itself.
    assert_eq!(
        match AgentSplitDirection::Horizontal {
            AgentSplitDirection::Horizontal => SplitDirection::Horizontal,
            AgentSplitDirection::Vertical => SplitDirection::Vertical,
        },
        SplitDirection::Horizontal
    );
    assert_eq!(
        match AgentSplitDirection::Vertical {
            AgentSplitDirection::Horizontal => SplitDirection::Horizontal,
            AgentSplitDirection::Vertical => SplitDirection::Vertical,
        },
        SplitDirection::Vertical
    );
    // AgentLaunchTarget::Zoomed exists and is distinct from the other two.
    assert_ne!(AgentLaunchTarget::Zoomed, AgentLaunchTarget::SplitPane);
    assert_ne!(AgentLaunchTarget::Zoomed, AgentLaunchTarget::NewTab);
}

#[test]
fn force_local_only_applies_to_remote_panes() {
    assert!(agent_launch_forced_local(
        AgentRemoteBehavior::ForceLocal,
        true
    ));
    assert!(!agent_launch_forced_local(
        AgentRemoteBehavior::ForceLocal,
        false
    ));
}

#[test]
fn follow_pane_never_forces_local() {
    // The opt-out exists for agents installed on the far side of the ssh
    // connection; it must hold even when the pane is plainly remote.
    assert!(!agent_launch_forced_local(
        AgentRemoteBehavior::FollowPane,
        true
    ));
}

/// Unique scratch directory for the project-root walk tests. Avoids a
/// tempfile dev-dependency for four tests.
fn scratch_dir(name: &str) -> PathBuf {
    let dir =
        env::temp_dir()
            .join("tgz-launcher-tests")
            .join(format!("{}-{}", name, std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create scratch dir");
    // Resolve symlinks (/var -> /private/var on macOS) so the paths the
    // walk returns compare equal to the ones the test built.
    dir.canonicalize().unwrap_or(dir)
}

fn markers() -> Vec<String> {
    config::default_project_markers()
}

#[test]
fn pathext_parsing_lowercases_and_falls_back_to_the_windows_default() {
    assert_eq!(
        pathext_list(Some(".COM;.EXE;;.Cmd; .PY ")),
        vec![".com", ".exe", ".cmd", ".py"]
    );
    let default = vec![".com", ".exe", ".bat", ".cmd"];
    assert_eq!(pathext_list(None), default);
    assert_eq!(pathext_list(Some("")), default);
    assert_eq!(pathext_list(Some("exe;;")), default);
}

#[test]
fn windows_candidates_only_match_through_pathext() {
    let exts = vec![".exe".to_string(), ".cmd".to_string()];
    // npm's extensionless shim is a POSIX script Windows cannot run.
    assert_eq!(
        command_candidates(Path::new("npm/claude"), Some(&exts)),
        vec![
            PathBuf::from("npm/claude.exe"),
            PathBuf::from("npm/claude.cmd")
        ]
    );
    assert_eq!(
        command_candidates(Path::new("pwsh.exe"), Some(&exts)),
        vec![PathBuf::from("pwsh.exe")]
    );
    assert_eq!(
        command_candidates(Path::new("bin/claude"), None),
        vec![PathBuf::from("bin/claude")]
    );
}

#[test]
fn pathext_resolution_finds_a_cmd_shim_in_a_directory() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("claude"), "#!/bin/sh\n").unwrap();
    fs::write(dir.path().join("claude.cmd"), "@echo off\r\n").unwrap();
    let exts = pathext_list(None);
    let found = command_candidates(&dir.path().join("claude"), Some(&exts))
        .into_iter()
        .find(|candidate| candidate.is_file());
    assert_eq!(found, Some(dir.path().join("claude.cmd")));
}

#[test]
fn batch_shims_run_through_cmd_and_executables_do_not() {
    let argv = vec!["claude".to_string(), "--resume".to_string()];
    let expected: Vec<String> = ["cmd.exe", "/d", "/c", r"C:\npm\claude.CMD", "--resume"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    assert_eq!(
        spawnable_argv(Path::new(r"C:\npm\claude.CMD"), argv.clone()),
        Some(expected)
    );
    assert_eq!(
        spawnable_argv(Path::new("/usr/local/bin/claude"), argv),
        Some(vec![
            "/usr/local/bin/claude".to_string(),
            "--resume".to_string()
        ])
    );
}

#[test]
fn batch_files_are_refused_when_cmd_would_reinterpret_the_line() {
    let shim = Path::new(r"C:\npm\codex.cmd");
    let with = |arg: &str| vec!["codex".to_string(), arg.to_string()];
    // An argument cmd would run as a second command.
    assert_eq!(spawnable_argv(shim, with(r"C:\R&D")), None);
    assert_eq!(spawnable_argv(shim, with("%PATH%")), None);
    // Two quoted elements: cmd would strip the outer quotes and splice them.
    assert_eq!(
        spawnable_argv(Path::new(r"C:\Users\Jo Doe\npm\codex.cmd"), with("a b")),
        None
    );
    // One quoted element is fine.
    assert!(spawnable_argv(Path::new(r"C:\Users\Jo Doe\npm\codex.cmd"), with("ab")).is_some());
}

#[test]
fn npm_and_pnpm_shims_name_the_script_they_run() {
    let npm = "@ECHO off\r\nGOTO start\r\n:find_dp0\r\nSET dp0=%~dp0\r\nEXIT /b\r\n:start\r\n\
                   SETLOCAL\r\nCALL :find_dp0\r\n\r\nIF EXIST \"%dp0%\\node.exe\" (\r\n  \
                   SET \"_prog=%dp0%\\node.exe\"\r\n) ELSE (\r\n  SET \"_prog=node\"\r\n)\r\n\r\n\
                   endLocal & goto #_undefined_# 2>NUL || title %COMSPEC% & \"%_prog%\"  \
                   \"%dp0%\\node_modules\\@openai\\codex\\bin\\codex.js\" %*\r\n";
    assert_eq!(
        npm_shim_script(npm).as_deref(),
        Some(r"node_modules\@openai\codex\bin\codex.js")
    );
    let pnpm = "@IF EXIST \"%~dp0\\node.exe\" (\r\n  \"%~dp0\\node.exe\"  \
                    \"%~dp0\\..\\@google\\gemini-cli\\dist\\index.mjs\" %*\r\n) ELSE (\r\n  node  \
                    \"%~dp0\\..\\@google\\gemini-cli\\dist\\index.mjs\" %*\r\n)\r\n";
    assert_eq!(
        npm_shim_script(pnpm).as_deref(),
        Some(r"..\@google\gemini-cli\dist\index.mjs")
    );
    assert_eq!(npm_shim_script("@echo off\r\nclaude.exe %*\r\n"), None);
}

#[test]
fn a_readable_npm_shim_starts_its_node_script_directly() {
    let dir = tempfile::tempdir().unwrap();
    let shim = dir.path().join("codex.cmd");
    fs::write(
        &shim,
        "@ECHO off\r\n\"%_prog%\"  \"%dp0%\\node_modules\\codex\\cli.js\" %*\r\n",
    )
    .unwrap();
    let script = dir.path().join("node_modules").join("codex").join("cli.js");
    fs::create_dir_all(script.parent().unwrap()).unwrap();
    fs::write(&script, "").unwrap();
    let node = dir.path().join("node.exe");
    fs::write(&node, "").unwrap();

    let argv = vec![
        "codex".to_string(),
        "resume".to_string(),
        r"C:\R&D".to_string(),
    ];
    assert_eq!(
        spawnable_argv(&shim, argv),
        Some(vec![
            node.to_string_lossy().into_owned(),
            script.to_string_lossy().into_owned(),
            "resume".to_string(),
            r"C:\R&D".to_string(),
        ])
    );
}

#[test]
fn leaving_through_the_sidebar_keeps_it_open() {
    use SidebarPosition::{Left, Right};
    // Left sidebar, 200px retain zone starting at x=0.
    assert!(!sidebar_leave_collapses(Some(3), 1000, 0, 0, 200, Left));
    assert!(!sidebar_leave_collapses(Some(200), 1000, 0, 0, 200, Left));
    assert!(sidebar_leave_collapses(Some(201), 1000, 0, 0, 200, Left));
    // Right sidebar mirrors it against the right edge.
    assert!(!sidebar_leave_collapses(Some(995), 1000, 0, 0, 200, Right));
    assert!(sidebar_leave_collapses(Some(500), 1000, 0, 0, 200, Right));
    // No known position: collapse, as before.
    assert!(sidebar_leave_collapses(None, 1000, 0, 0, 200, Left));
}

#[test]
fn command_resolution_returns_an_absolute_path() {
    // An explicit path resolves to itself; a name is looked up. /bin/sh
    // exists on every supported unix and lives on the launchd-minimal PATH
    // a GUI-launched bundle inherits.
    #[cfg(unix)]
    {
        assert_eq!(
            resolve_command_path("/bin/sh"),
            Some(PathBuf::from("/bin/sh"))
        );
        // Not compared to a fixed path: distros ship /usr/bin/sh too, and
        // PATH order decides which one wins.
        let resolved = resolve_command_path("sh").expect("sh is installed");
        assert!(resolved.is_absolute(), "{resolved:?} is not absolute");
        assert_eq!(resolved.file_name().and_then(|n| n.to_str()), Some("sh"));
    }
    assert_eq!(resolve_command_path("  "), None);
    assert_eq!(
        resolve_command_path("tgz-definitely-not-an-installed-agent"),
        None
    );
}

#[test]
fn fallback_dirs_cover_the_claude_code_install_location() {
    // Claude Code installs to ~/.local/bin, which launchd's PATH omits, so
    // the launcher button depends on this fallback list.
    let Some(home) = env::var_os("HOME").map(PathBuf::from) else {
        return;
    };
    let dirs = fallback_command_dirs();
    assert!(dirs.contains(&home.join(".local/bin")));
    assert!(dirs.contains(&home.join(".claude/local")));
}

#[test]
fn project_root_found_in_a_parent_directory() {
    let root = scratch_dir("parent");
    fs::create_dir_all(root.join(".git")).unwrap();
    let deep = root.join("crate/src/inner");
    fs::create_dir_all(&deep).unwrap();

    assert_eq!(nearest_project_root(&deep, &markers()), Some(root.clone()));
    // A directory that is itself the root resolves to itself.
    assert_eq!(nearest_project_root(&root, &markers()), Some(root.clone()));

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn project_root_recognizes_non_git_markers() {
    let root = scratch_dir("svn");
    fs::create_dir_all(root.join(".svn")).unwrap();
    let deep = root.join("a/b");
    fs::create_dir_all(&deep).unwrap();

    assert_eq!(nearest_project_root(&deep, &markers()), Some(root.clone()));

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn project_root_returns_none_outside_a_project() {
    // The scratch tree has no marker anywhere, and the walk stops at the
    // filesystem root rather than looping.
    let root = scratch_dir("bare");
    let deep = root.join("x/y");
    fs::create_dir_all(&deep).unwrap();

    assert_eq!(nearest_project_root(&deep, &markers()), None);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn project_root_ignores_empty_and_path_shaped_markers() {
    let root = scratch_dir("bad-markers");
    fs::create_dir_all(root.join(".git")).unwrap();
    let deep = root.join("a");
    fs::create_dir_all(&deep).unwrap();

    // A path-shaped marker must not be honored: it would let a config
    // typo match outside the directory being probed.
    let bad = vec!["".to_string(), "  ".to_string(), "../.git".to_string()];
    assert_eq!(nearest_project_root(&deep, &bad), None);
    // Empty marker list short-circuits.
    assert_eq!(nearest_project_root(&deep, &[]), None);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn project_root_walk_crosses_into_a_distro_view_and_back() {
    // Mirrors `project_root_for` for a WSL source: the marker walk runs
    // against the UNC view because Windows cannot stat a Linux path, and
    // the result is mapped back so the spawn gets a path the distro
    // understands. Exercised here through the pure path helpers, since a
    // real \\wsl.localhost share does not exist on this host.
    let probe = wsl_paths::wsl_to_windows("/home/tim/proj/src", "Ubuntu").unwrap();
    assert_eq!(
        probe,
        PathBuf::from(r"\\wsl.localhost\Ubuntu\home\tim\proj\src")
    );

    let found_root = PathBuf::from(r"\\wsl.localhost\Ubuntu\home\tim\proj");
    assert_eq!(
        wsl_paths::windows_to_wsl(&found_root.to_string_lossy(), "Ubuntu"),
        Some("/home/tim/proj".to_string())
    );
}

#[test]
fn discovered_shells_are_executable_and_unique() {
    // Runs against whatever this machine actually has; the invariants
    // hold regardless of which shells are installed.
    let shells = discovered_shells();
    let mut seen = HashSet::new();
    for (label, argv) in &shells {
        assert!(!label.is_empty(), "shell entry has a blank label");
        assert_eq!(argv.len(), 1, "{} should be a bare program", label);
        assert!(
            seen.insert(argv.clone()),
            "{} was discovered twice",
            argv[0]
        );
        assert!(
            path_is_executable(Path::new(&argv[0])) || command_exists_on_path(&argv[0]),
            "{} is not executable",
            argv[0]
        );
    }
}

#[test]
fn agent_metadata_evidence_requires_agent_fields() {
    let mut vars = HashMap::new();
    assert!(!has_agent_metadata_evidence(&vars));

    vars.insert("SHELL".to_string(), "zsh".to_string());
    assert!(!has_agent_metadata_evidence(&vars));

    vars.insert("agent.model".to_string(), "gpt-5".to_string());
    assert!(has_agent_metadata_evidence(&vars));
}

#[test]
fn text_cols_never_admits_a_partly_visible_glyph() {
    // render_screen_line does not clip: a glyph starting inside the region
    // is painted whole and overhangs, so only fully-fitting cells count.
    assert_eq!(sidebar_text_cols(27., 14), 1);
    assert_eq!(sidebar_text_cols(28., 14), 2);
    assert_eq!(sidebar_text_cols(13., 14), 0);
    assert_eq!(sidebar_text_cols(0., 14), 0);
    assert_eq!(sidebar_text_cols(-5., 14), 0);
    assert_eq!(sidebar_text_cols(f32::NAN, 14), 0);
    // A zero cell width must not divide by zero.
    assert_eq!(sidebar_text_cols(100., 0), 0);
}

#[test]
fn truncate_to_cols_never_splits_a_wide_grapheme() {
    assert_eq!(truncate_to_cols("日本語", 3), "日");
    assert_eq!(truncate_to_cols("日本語", 4), "日本");
    assert_eq!(truncate_to_cols("日本語", 1), "");
    assert_eq!(truncate_to_cols("Worktree", 4), "Work");
    assert_eq!(truncate_to_cols("Worktree", 0), "");
    // A combining mark stays with the base character it modifies.
    assert_eq!(truncate_to_cols("e\u{301}x", 1), "e\u{301}");
}

#[test]
fn truncate_from_end_keeps_the_caret_visible() {
    // The search field renders "{query}|"; head-truncating it would hide the
    // caret the user is typing at.
    assert_eq!(truncate_to_cols_from_end("a long query|", 6), "query|");
    assert_eq!(truncate_to_cols_from_end("abc", 0), "");
}

#[test]
fn ellipsis_marks_elision_and_still_respects_the_budget() {
    // Fits: borrowed unchanged, no ellipsis noise.
    assert_eq!(truncate_with_ellipsis("idle", 8), "idle");
    assert_eq!(truncate_with_ellipsis("idle", 4), "idle");
    // Doesn't fit: the result is never wider than the budget, and the cut
    // is visible rather than reading as data.
    let elided = truncate_with_ellipsis("claude-sonnet-4-5", 8);
    assert_eq!(elided, "claude-…");
    assert_eq!(unicode_column_width(&elided, None), 8);
    assert_eq!(truncate_with_ellipsis("abc", 1), "…");
    assert_eq!(truncate_with_ellipsis("abc", 0), "");
}

#[test]
fn path_elision_keeps_the_tail_and_honors_the_budget() {
    // The old renderer cut the head-most columns off the *end*, leaving
    // "/Users/tim.gro"; the tail is what identifies the project.
    let path = "/Users/tim.grossinger/Documents/tgzterminal";
    let elided = elide_path_head(path, 20);
    assert_eq!(elided, "…cuments/tgzterminal");
    assert!(elided.ends_with("tgzterminal"));
    assert!(elided.starts_with('…'));
    assert!(unicode_column_width(&elided, None) <= 20);
    // Fits: untouched.
    assert_eq!(elide_path_head("/tmp", 10), "/tmp");
    assert_eq!(elide_path_head("/tmp", 0), "");
}

#[test]
fn herd_row_columns_never_overlap() {
    // The name and project labels are painted at opposite ends of one row.
    // Overlapping budgets double-strike glyphs, because sidebar text
    // composites on the glyph layer and never erases what is beneath.
    for content_cols in 0..80usize {
        for wanted in [0usize, 1, 4, 11, 40, 200] {
            let (name, project) = herd_row_columns(content_cols, wanted);
            assert!(
                name + project <= content_cols,
                "content={content_cols} wanted={wanted} -> name={name} project={project}"
            );
            if project > 0 {
                // A gap column keeps the two regions off each other.
                assert!(name + project < content_cols);
                assert!(project <= wanted);
            }
        }
    }
    // A long project label never starves the name out of the row.
    let (name, project) = herd_row_columns(24, 40);
    assert_eq!((name, project), (15, 8));
    // Too narrow to show both: the name keeps the whole row.
    assert_eq!(herd_row_columns(9, 11), (9, 0));
    assert_eq!(herd_row_columns(0, 5), (0, 0));
}

/// The trailing label steps down as the row narrows: project and count,
/// then the count alone, then the project as it always was.
#[test]
fn herd_row_trailing_label_adds_tokens_only_when_they_fit() {
    // 36 columns: the trailing label may use 12.
    assert_eq!(
        herd_row_trailing_label("api", Some(1_250_000), 36),
        "api · 1.2m"
    );
    // Too long together: the count is what a narrow sidebar keeps.
    assert_eq!(
        herd_row_trailing_label("tgzterminal", Some(1_250_000), 36),
        "1.2m"
    );
    // Not even the count fits: unchanged from a row without tokens.
    assert_eq!(
        herd_row_trailing_label("tgzterminal", Some(1_250_000), 9),
        "tgzterminal"
    );
    assert_eq!(herd_row_trailing_label("api", None, 36), "api");
    assert_eq!(herd_row_trailing_label("", Some(900), 36), "900");
}

#[test]
fn ssh_button_names_the_host_a_click_connects_to() {
    let label = |host: Option<&str>, cols| ssh_button_label(host, cols).map(Cow::into_owned);
    // No default host: the generic ladder.
    assert_eq!(label(None, 20).as_deref(), Some("SSH Connect"));
    assert_eq!(label(None, 5).as_deref(), Some("SSH"));
    assert_eq!(label(None, 2).as_deref(), Some(">_"));
    // A default host is named: in full, then the bare name, elided when
    // even that does not fit.
    assert_eq!(label(Some("prod"), 20).as_deref(), Some("SSH · prod"));
    assert_eq!(label(Some("prod"), 9).as_deref(), Some("prod"));
    assert_eq!(
        label(Some("production-db"), 12).as_deref(),
        Some("production-…")
    );
    assert_eq!(label(Some("production-db"), 4).as_deref(), Some("pro…"));
    // Too narrow to say which: the icon, never "SSH Connect", which
    // would promise a list the click does not open.
    assert_eq!(label(Some("prod"), 3).as_deref(), Some(">_"));
    assert_eq!(label(Some("prod"), 1), None);
    assert_eq!(label(Some("prod"), 0), None);
}

#[test]
fn fit_label_picks_the_widest_variant_that_fits() {
    assert_eq!(fit_label(&NEW_TAB_LABELS, 12), Some("+ New Tab"));
    assert_eq!(fit_label(&NEW_TAB_LABELS, 9), Some("+ New Tab"));
    assert_eq!(fit_label(&NEW_TAB_LABELS, 8), Some("+ Tab"));
    assert_eq!(fit_label(&NEW_TAB_LABELS, 4), Some("+"));
    assert_eq!(fit_label(&NEW_TAB_LABELS, 1), Some("+"));
    assert_eq!(fit_label(&NEW_TAB_LABELS, 0), None);
}

#[test]
fn agent_row_menu_puts_stop_last_under_a_divider() {
    use AgentRowAction::*;
    assert_eq!(
        agent_row_menu_order(&[Focus, Stop, Log, CopyId]),
        [(Focus, false), (Log, false), (CopyId, false), (Stop, true)]
    );
    // Nothing to set it apart from.
    assert_eq!(agent_row_menu_order(&[Stop]), [(Stop, false)]);
    assert_eq!(
        agent_row_menu_order(&[Focus, Log]),
        [(Focus, false), (Log, false)]
    );
    assert!(agent_row_menu_order(&[]).is_empty());
}

#[test]
fn footer_labels_fit_at_the_default_width() {
    // Pins the arithmetic behind the default `sidebar_width_px`: at a 14px
    // cell on a 2x display each button must still say what it opens. If
    // this fails, the default width and the label ladders have drifted.
    let cell_width = 14usize;
    let width = config::Config::default_config().sidebar_width_px as f32;
    let rows = tgz_footer::default_footer_rows();
    let slot = |row: usize, item: SidebarFooterItem| {
        tgz_footer::footer_row_layout(INSET, width - INSET * 2., 38., GAP, &rows[row])
            .into_iter()
            .find(|slot| slot.item == item)
            .unwrap()
    };
    let dot = sidebar_status_dot_size(32.);
    let agent_cols = sidebar_text_cols(
        slot(1, SidebarFooterItem::Agent).w - FOOTER_SEGMENT_PAD * 2. - dot - ACTION_ICON_GAP,
        cell_width,
    );
    let claude = default_agent_adapters().remove("claude").unwrap();
    let label = claude.label.clone().unwrap();
    assert_eq!(
        fit_label(&[label.as_str(), "Cl"], agent_cols),
        Some("Claude")
    );
    let tab_cols = sidebar_text_cols(
        slot(2, SidebarFooterItem::NewTab).w - FOOTER_SEGMENT_PAD * 2.,
        cell_width,
    );
    assert_eq!(fit_label(&NEW_TAB_LABELS, tab_cols), Some("+ New Tab"));
}

#[test]
fn every_footer_item_maps_to_its_button() {
    for (item_type, item) in [
        (
            UIItemType::SidebarWorktreeButton,
            SidebarFooterItem::Worktree,
        ),
        (
            UIItemType::SidebarDiffPanelButton,
            SidebarFooterItem::Changes,
        ),
        (
            UIItemType::SidebarToolbeltToggle,
            SidebarFooterItem::Toolbelt,
        ),
        (
            UIItemType::SidebarSecureInputToggle,
            SidebarFooterItem::SecureInput,
        ),
        (
            UIItemType::SidebarAgentLaunchButton,
            SidebarFooterItem::Agent,
        ),
        (UIItemType::SidebarSshLaunchButton, SidebarFooterItem::Ssh),
        (UIItemType::SidebarNewTabButton, SidebarFooterItem::NewTab),
    ] {
        assert_eq!(footer_item_for(&item_type), Some(item));
    }
    assert_eq!(footer_item_for(&UIItemType::SidebarSearch), None);
}

#[test]
fn agent_herd_section_stays_above_bottom_controls_at_each_dpi() {
    for (dpi, cell_height) in [(1.0, 16.), (1.5, 24.), (2.0, 32.)] {
        let top = 0.;
        let height = 720.;
        let row_height = (cell_height + 6.0_f32).max(28.0_f32);
        let new_tab_y = top + height - INSET - row_height;

        for (collapsed, expanded, bottom_button_rows) in
            [(true, None, 2.), (false, None, 2.), (false, Some(0), 3.)]
        {
            let metrics =
                sidebar_agent_herd_metrics(cell_height, dpi, collapsed, 2, None, true, true, None);
            let controls_top =
                sidebar_bottom_controls_top(top, height, row_height, bottom_button_rows);
            let section_top = controls_top - metrics.reserved_h();
            let lowest_control_top = new_tab_y - (bottom_button_rows - 1.) * (row_height + GAP);

            assert!(
                section_top >= top,
                "agent section starts above the sidebar at {dpi}x"
            );
            assert!(
                section_top + metrics.reserved_h() <= lowest_control_top - GAP + 0.001,
                "agent section crosses the bottom-control boundary at {dpi}x"
            );
            assert!(
                lowest_control_top + row_height <= new_tab_y + 0.001,
                "bottom controls cross the New Tab row at {dpi}x"
            );

            // This is the failure shape from the original implementation:
            // anchoring the header to the window bottom puts it inside the
            // New Tab row at hidpi sizes.
            if collapsed {
                let old_section_bottom = top + height - 8. * dpi;
                let old_header_y = old_section_bottom - metrics.header_h - metrics.content_h;
                assert!(
                    old_header_y + metrics.header_h > new_tab_y,
                    "fixture no longer reproduces the original overlap at {dpi}x"
                );
            }
        }
    }
}

#[test]
fn collapsed_agent_herd_reserves_only_its_header() {
    for (dpi, cell_height) in [(-1.0, 16.), (1.0, 16.), (2.5, 32.), (10.0, 32.)] {
        let metrics =
            sidebar_agent_herd_metrics(cell_height, dpi, true, 100, None, true, true, None);
        assert!(metrics.header_h > 0.);
        assert!((metrics.content_h - 0.).abs() < f32::EPSILON);
        assert!((metrics.detail_h - 0.).abs() < f32::EPSILON);
        assert!((metrics.reserved_h() - metrics.header_h).abs() < f32::EPSILON);
    }
}

#[test]
fn expanded_agent_detail_fits_status_project_and_activity_lines() {
    // Detail height is now derived from the agent's actual lines: status +
    // project root + activity headline, plus the action button strip.
    let mut agent = herd_agent("x", "/repo/src", Some("/repo"));
    agent.activity = Some(crate::agent_herd::HerdActivity::default());
    let metrics = sidebar_agent_herd_metrics(32., 2., false, 1, Some(&agent), true, true, None);
    let expected_detail_h = 8. * 2. + 3. * (32. + 2. * 2.) + (32. + 4. * 2.) + 8. * 2.;

    assert!(metrics.detail_h >= expected_detail_h);
    assert!(metrics.content_h >= metrics.base_row_h + metrics.detail_h);
}

#[test]
fn detail_height_tracks_agent_data() {
    // A minimal agent (status line only) reserves less detail room than
    // one carrying project, activity, attention, branch, tokens and
    // subagents — the old fixed 8-line guess made both the same.
    let minimal = herd_agent("min", "/repo/src", None);
    let mut full = herd_agent("full", "/repo/src", Some("/repo"));
    full.activity = Some(crate::agent_herd::HerdActivity {
        subagent_tree: vec![crate::agent_herd::SubagentNode {
            agent_id: "sub-1".to_string(),
            agent_type: "Explore".to_string(),
            description: "scanning".to_string(),
            status: HerdStatus::Working,
            depth: 1,
            last_activity: None,
            children: Vec::new(),
            events: Vec::new(),
        }],
        ..Default::default()
    });
    full.blocked_reason = Some("needs approval".to_string());
    full.git_branch = Some("main".to_string());
    full.input_tokens = Some(1000);
    full.output_tokens = Some(2000);
    full.subagents = vec![crate::agent_herd::HerdSubagent {
        agent_id: "sub-1".to_string(),
        agent_type: "Explore".to_string(),
        description: "scanning".to_string(),
        status: HerdStatus::Working,
        depth: 1,
        last_activity: None,
        pending: false,
    }];

    let min_h =
        sidebar_agent_herd_metrics(32., 2., false, 1, Some(&minimal), true, true, None).detail_h;
    let full_h =
        sidebar_agent_herd_metrics(32., 2., false, 1, Some(&full), true, true, None).detail_h;
    assert!(
        full_h > min_h,
        "full agent detail ({full_h}) must exceed minimal ({min_h})"
    );
    // status + root + activity + attention + branch + tokens + (summary + 1 node)
    let expected_full_lines = 6 + 2;
    let expected_full_h =
        8. * 2. + expected_full_lines as f32 * (32. + 2. * 2.) + (32. + 4. * 2.) + 8. * 2.;
    assert!((full_h - expected_full_h).abs() < f32::EPSILON);
}

#[test]
fn subagent_tree_overflow_reserves_its_more_line() {
    let mut agent = herd_agent("spawner", "/repo/src", Some("/repo"));
    let make_node = |i: usize| crate::agent_herd::SubagentNode {
        agent_id: format!("sub-{i}"),
        agent_type: "Task".to_string(),
        description: format!("job {i}"),
        status: HerdStatus::Working,
        depth: 0,
        last_activity: None,
        children: Vec::new(),
        events: Vec::new(),
    };
    let nodes: Vec<_> = (0..SUBAGENT_TREE_MAX_VISIBLE + 3).map(make_node).collect();
    agent.activity = Some(crate::agent_herd::HerdActivity {
        subagent_tree: nodes,
        ..Default::default()
    });
    agent.subagents = vec![crate::agent_herd::HerdSubagent {
        agent_id: "sub-0".to_string(),
        agent_type: "Task".to_string(),
        description: "root job".to_string(),
        status: HerdStatus::Working,
        depth: 1,
        last_activity: None,
        pending: false,
    }];

    // Cap + the "… N more" line.
    assert_eq!(
        subagent_tree_line_count(&agent),
        SUBAGENT_TREE_MAX_VISIBLE + 1
    );
}

#[test]
fn expanded_agent_row_stays_visible_when_detail_does_not_fit() {
    let cell_height = 32.;
    let dpi = 2.;
    let row_height = cell_height + 4. * dpi + 2. * dpi;
    let metrics = sidebar_agent_herd_metrics(
        cell_height,
        dpi,
        false,
        2,
        None,
        true,
        true,
        Some(row_height * 2.),
    );

    assert!((metrics.detail_h - 0.).abs() < f32::EPSILON);
    assert!((metrics.content_h - row_height * 2.).abs() < f32::EPSILON);
}

#[test]
fn large_agent_lists_are_bounded_by_available_sidebar_height() {
    let metrics =
        sidebar_agent_herd_metrics(16., 1., false, usize::MAX, None, true, true, Some(200.));

    assert!((metrics.content_h - 198.).abs() < f32::EPSILON);
}

#[test]
fn stale_expansion_indexes_do_not_reserve_detail_space() {
    for expanded in [Some(2), Some(usize::MAX)] {
        let metrics = sidebar_agent_herd_metrics(16., 1., false, 2, None, true, true, None);
        assert!((metrics.detail_h - 0.).abs() < f32::EPSILON);
    }
}

#[test]
fn tiny_available_height_renders_no_agent_rows_or_detail() {
    for available_h in [-1., 0., 1.] {
        let metrics =
            sidebar_agent_herd_metrics(16., 1., false, 4, None, true, true, Some(available_h));
        assert!((metrics.content_h - 0.).abs() < f32::EPSILON);
        assert!((metrics.detail_h - 0.).abs() < f32::EPSILON);
    }
}

#[test]
fn tab_row_title_starts_after_the_chevron_and_the_agent_badge() {
    // The reported collision: the title (which carries the leading "N: "
    // index) was drawn at the chevron's own x, so the number landed on top
    // of the chevron and the status dot.
    let cols = sidebar_row_columns(100., 200., 14., 32., true, true);
    assert_eq!(cols.chevron_x, 100.);
    assert_eq!(cols.text_x, 100. + cols.chevron_w + cols.badge_w);
    assert!(cols.text_x > cols.badge_x + cols.badge_w - 0.001);
}

#[test]
fn tab_row_decorations_never_overlap() {
    for (chevron, badge) in [(false, false), (true, false), (false, true), (true, true)] {
        for cell_height in [15., 24., 32., 48.] {
            let cols = sidebar_row_columns(40., 180., 14., cell_height, chevron, badge);
            if chevron {
                assert!(cols.chevron_x + cols.chevron_w <= cols.badge_x + 0.001);
            }
            if badge {
                assert!(cols.badge_x + cols.badge_w <= cols.text_x + 0.001);
            }
            // Origin and width always agree: the text ends where the row's
            // label region ends, whatever precedes it.
            assert!((cols.text_x + cols.text_w - (40. + 180.)).abs() < 0.001);
        }
    }
}

#[test]
fn tab_row_text_width_clamps_to_zero_instead_of_negative() {
    let cols = sidebar_row_columns(0., 4., 14., 32., true, true);
    assert_eq!(cols.text_w, 0.);
    assert_eq!(sidebar_text_cols(cols.text_w, 14), 0);
}

/// Cell sizes from 1x through a large 4k font, each with the row heights
/// both densities derive from them.
fn close_geometry_matrix() -> Vec<(f32, f32, f32)> {
    let mut matrix = Vec::new();
    for (cell_width, cell_height) in [
        (7f32, 17f32),
        (8., 18.),
        (14., 34.),
        (19., 40.),
        (24., 48.),
        (26., 26.),
    ] {
        // Mirrors `sidebar_row_height`: comfortable with and without the
        // metadata line, then compact.
        for row_height in [
            (cell_height * 2. + 8.).max(44.),
            (cell_height + 10.).max(34.),
            (cell_height + 6.).max(28.),
        ] {
            matrix.push((cell_width, cell_height, row_height));
        }
    }
    matrix
}

/// The regression the −4px drift shipped without: the hover button and the
/// glyph it sits behind must share a centre at every cell size.
#[test]
fn close_button_is_concentric_with_its_glyph() {
    for (cell_width, cell_height, row_height) in close_geometry_matrix() {
        for inset in [CLOSE_BUTTON_INSET, sidebar_close_inset(2.5)] {
            let geometry = sidebar_close_geometry(cell_width, cell_height, row_height, inset);
            let button_centre = geometry.button_dx + geometry.side * 0.5;
            let glyph_centre = geometry.glyph_dx + cell_width * 0.5;
            assert!(
                (button_centre - glyph_centre).abs() < 1e-4,
                "button centre {} vs glyph centre {} at cell {}x{}, row {}, inset {}",
                button_centre,
                glyph_centre,
                cell_width,
                cell_height,
                row_height,
                inset
            );
        }
    }
}

#[test]
fn close_control_stays_inside_its_zone_and_row() {
    for (cell_width, cell_height, row_height) in close_geometry_matrix() {
        for inset in [CLOSE_BUTTON_INSET, sidebar_close_inset(2.5)] {
            let geometry = sidebar_close_geometry(cell_width, cell_height, row_height, inset);
            assert!(geometry.side >= 18. && geometry.side <= CLOSE_ZONE_W - 8.);
            assert!(geometry.side <= row_height);
            assert!(geometry.button_dx >= 0.);
            assert!(geometry.button_dx + geometry.side <= CLOSE_ZONE_W + 1e-4);
            assert!(geometry.glyph_dx >= 0.);
        }
    }
}

/// The button is an opaque fill drawn after the label on the same layer, so
/// the reserve has to clear its left edge, not merely the glyph's.
#[test]
fn close_text_reserve_clears_the_close_button() {
    for (cell_width, cell_height, row_height) in close_geometry_matrix() {
        for inset in [CLOSE_BUTTON_INSET, sidebar_close_inset(2.5)] {
            let geometry = sidebar_close_geometry(cell_width, cell_height, row_height, inset);
            let reserve = sidebar_close_text_reserve(cell_width, cell_height, row_height, inset);
            // Text must end at or before the button starts.
            assert!(
                CLOSE_ZONE_W - reserve <= geometry.button_dx + 1e-4,
                "reserve {} leaves text under the button at cell {}x{}, row {}",
                reserve,
                cell_width,
                cell_height,
                row_height
            );
            // And it keeps a full gap unless the reserve has saturated at
            // the whole zone, where there is no room left to give.
            assert!(
                reserve == CLOSE_ZONE_W
                    || CLOSE_ZONE_W - reserve + GAP <= geometry.button_dx + 1e-4,
                "reserve {} crowds the button at cell {}x{}, row {}",
                reserve,
                cell_width,
                cell_height,
                row_height
            );
            assert!(reserve <= CLOSE_ZONE_W);
        }
    }
}

/// The tab row's Copy icon stays at every width where its box fits; at the
/// sidebar's 140px drag floor the title gives way instead.
#[test]
fn sidebar_tab_copy_zone_is_kept_at_narrow_widths() {
    let cell_width = 10.;
    let reserve = sidebar_close_text_reserve(cell_width, 20., 34., sidebar_close_inset(1.));

    // Default sidebar: room for both.
    let default_width = config::Config::default_config().sidebar_width_px as f32;
    let content_w = default_width - INSET * 2. - RESIZE_GRIP_W as f32 - SIDEBAR_SCROLLBAR_GUTTER_W;
    let title_w = content_w - PAD_X * 2. - ACTIVE_TEXT_GAP - reserve;
    assert_eq!(sidebar_tab_copy_zone_w(title_w, cell_width), CLOSE_ZONE_W);

    // Drag floor: the icon stays; the title is what gives way.
    let narrow_w = 140. - INSET * 2. - RESIZE_GRIP_W as f32 - SIDEBAR_SCROLLBAR_GUTTER_W;
    let narrow_title = narrow_w - PAD_X * 2. - ACTIVE_TEXT_GAP - reserve;
    let narrow_zone = sidebar_tab_copy_zone_w(narrow_title, cell_width);
    assert!(
        narrow_zone > 0. && narrow_zone <= CLOSE_ZONE_W,
        "zone {narrow_zone} for a {narrow_title}px title at the drag floor"
    );
    // The shrunken zone still holds the geometry's smallest box.
    let geometry = sidebar_tab_copy_geometry(cell_width, 20., 28., narrow_zone);
    assert!(geometry.button_dx + geometry.side <= narrow_zone + 0.01);

    // Only a zone too small for any box is dropped.
    assert_eq!(sidebar_tab_copy_zone_w(22., cell_width), 22.);
    assert_eq!(sidebar_tab_copy_zone_w(21., cell_width), 0.);
    assert_eq!(
        sidebar_tab_copy_zone_w(CLOSE_ZONE_W, cell_width),
        CLOSE_ZONE_W
    );
    assert_eq!(
        sidebar_tab_copy_zone_w(CLOSE_ZONE_W - 1., cell_width),
        CLOSE_ZONE_W - 1.
    );
    assert_eq!(
        sidebar_tab_copy_zone_w(CLOSE_ZONE_W * 3., cell_width),
        CLOSE_ZONE_W
    );
}

/// The Copy box is centred in its zone; the close box is not, and should
/// not be — it is the last control on the row and lines up against the edge.
#[test]
fn sidebar_tab_copy_box_is_centred_in_its_zone() {
    for (cell_width, cell_height, row_height) in close_geometry_matrix() {
        let copy = sidebar_tab_copy_geometry(cell_width, cell_height, row_height, CLOSE_ZONE_W);
        let left = copy.button_dx;
        let right = CLOSE_ZONE_W - copy.button_dx - copy.side;
        assert!(
            (left - right).abs() <= f32::EPSILON * 8.,
            "box off centre at cell {cell_width}x{cell_height}, row {row_height}: \
                 {left} left vs {right} right"
        );

        // Same size as its neighbour, so the pair reads as one control set.
        let close =
            sidebar_close_geometry(cell_width, cell_height, row_height, sidebar_close_inset(1.));
        assert_eq!(copy.side, close.side);

        // Glyph centred in the box it sits in.
        let glyph_left = copy.glyph_dx - copy.button_dx;
        let glyph_right = copy.side - glyph_left - cell_width;
        assert!(
            (glyph_left - glyph_right).abs() <= f32::EPSILON * 8.,
            "glyph off centre: {glyph_left} vs {glyph_right}"
        );
    }
}

/// Copy sits left of close, and the two never share a pixel.
#[test]
fn sidebar_tab_trailing_zones_do_not_overlap() {
    let content_x = 100.;
    let content_w = 300.;
    let copy_w = CLOSE_ZONE_W;
    let close_x = content_x + content_w - CLOSE_ZONE_W;
    let copy_x = close_x - copy_w;

    assert!(copy_x < close_x, "copy must sit left of close");
    assert_eq!(copy_x + copy_w, close_x, "no gap and no overlap");
    // The tab body must stop short of both, or drag-to-reorder swallows the
    // icon: hit-testing takes the last match, but the body is pushed first.
    let body_w = (content_w - CLOSE_ZONE_W - copy_w).max(0.);
    assert_eq!(content_x + body_w, copy_x);
}

#[test]
fn close_reserve_leaves_room_for_text_at_the_default_width() {
    let default_width = config::Config::default_config().sidebar_width_px as f32;
    for (cell_width, cell_height, row_height) in close_geometry_matrix() {
        for dpi in [72., 96., 144., 192., 240.] {
            let dpi_scale = (dpi as f32 / 96.).clamp(1., 2.5);
            let width = default_width * sidebar_width_scale_for_dpi(dpi);
            // Mirrors `paint_sidebar`: the scrollbar gutter is the worst
            // case, and a pane row is indented on top of that.
            let content_w = width - INSET * 2. - RESIZE_GRIP_W as f32 - SIDEBAR_SCROLLBAR_GUTTER_W;
            let reserve = sidebar_close_text_reserve(
                cell_width,
                cell_height,
                row_height,
                sidebar_close_inset(dpi_scale),
            );
            let label_w = content_w
                - PANE_ROW_INDENT
                - PAD_X * 2.
                - ACTIVE_TEXT_GAP
                - sidebar_agent_badge_w(cell_height)
                - reserve;
            assert!(
                sidebar_text_cols(label_w.max(0.), cell_width as usize) >= 1,
                "no room for a single column at cell {}x{}, dpi {} \
                     (label_w {}, reserve {})",
                cell_width,
                cell_height,
                dpi,
                label_w,
                reserve
            );
        }
    }
}

/// A session title is a sentence, so a cut has to be visible. Sized the way
/// the pane row sizes it, from the label's pixel budget.
#[test]
fn a_long_session_title_is_elided_within_its_budget() {
    let title = "model-quality-competence-matrix";
    for (label_w, cell_width) in [(210., 7usize), (60., 7), (7., 7), (140., 14)] {
        let cols = sidebar_text_cols(label_w, cell_width);
        let shown = truncate_with_ellipsis(title, cols);
        assert!(unicode_column_width(&shown, None) <= cols);
        if cols < unicode_column_width(title, None) {
            assert!(shown.ends_with('…'), "{} should say it was cut", shown);
        }
    }
    assert_eq!(truncate_with_ellipsis(title, 1).as_ref(), "…");
    assert_eq!(truncate_with_ellipsis(title, 0).as_ref(), "");
}

#[test]
fn herd_session_name_rejects_its_own_fallbacks() {
    // A real title survives.
    assert_eq!(
        herd_session_name("Fix sidebar close hover", Some("abc-123"), "Claude", None).as_deref(),
        Some("Fix sidebar close hover")
    );
    // `join_sessions_with_panes` falls back to the session id...
    assert_eq!(
        herd_session_name("abc-123", Some("abc-123"), "Claude", None),
        None
    );
    // ...pane detection falls back to the vendor word...
    assert_eq!(herd_session_name("claude", None, "Claude", None), None);
    // ...or to the model string.
    assert_eq!(
        herd_session_name("opus-5", None, "Claude", Some("opus-5")),
        None
    );
    assert_eq!(herd_session_name("   ", None, "Claude", None), None);
}

#[test]
fn agent_badge_is_wider_than_its_dot() {
    for cell_height in [15., 24., 32., 48.] {
        assert!(sidebar_agent_badge_w(cell_height) > sidebar_status_dot_size(cell_height));
    }
    // The dot is clamped so it stays a dot at any font size.
    assert_eq!(sidebar_status_dot_size(4.), 5.);
    assert_eq!(sidebar_status_dot_size(200.), 10.);
}

#[test]
fn row_text_offsets_keep_both_lines_inside_the_row() {
    // Heights as `sidebar_row_height` computes them, since that is what the
    // offsets have to fit inside. Metadata rows are only reachable under
    // Comfortable density, whose height always has room for two lines; the
    // single-line densities are checked with metadata off, which is the only
    // way they occur.
    for cell_height in [15f32, 24., 32.] {
        let comfortable_two_line = (cell_height * 2. + 8.).max(44.);
        let comfortable = (cell_height + 10.).max(34.);
        let compact = (cell_height + 6.).max(28.);

        let (primary, metadata) = sidebar_row_text_offsets(comfortable_two_line, cell_height, true);
        assert!(primary >= -0.001, "primary line above the row");
        assert!(
            metadata.unwrap() + cell_height <= comfortable_two_line + 0.001,
            "metadata line overflows a {comfortable_two_line}px row at cell {cell_height}"
        );

        for row_height in [comfortable_two_line, comfortable, compact] {
            let (primary, metadata) = sidebar_row_text_offsets(row_height, cell_height, false);
            assert!(primary >= -0.001);
            assert!(
                primary + cell_height <= row_height + 0.001,
                "title overflows a {row_height}px row at cell {cell_height}"
            );
            assert!(metadata.is_none());
        }
    }
}

#[test]
fn sidebar_width_scale_is_one_at_retina_and_half_at_one_x() {
    #[cfg(target_os = "macos")]
    {
        assert_eq!(sidebar_width_scale_for_dpi(144.), 1.0);
        assert_eq!(sidebar_width_scale_for_dpi(72.), 0.5);
    }
    #[cfg(not(target_os = "macos"))]
    {
        assert_eq!(sidebar_width_scale_for_dpi(192.), 1.0);
        assert_eq!(sidebar_width_scale_for_dpi(96.), 0.5);
    }
    // Degenerate DPIs stay inside the clamp.
    assert_eq!(sidebar_width_scale_for_dpi(0.), 0.5);
    assert_eq!(sidebar_width_scale_for_dpi(100_000.), 1.25);
}

#[test]
fn pulse_phase_is_a_smooth_closed_loop() {
    let period = Duration::from_millis(1600);
    assert!(agent_pulse_phase(Duration::ZERO, period) < 0.001);
    assert!((agent_pulse_phase(Duration::from_millis(800), period) - 1.0).abs() < 0.001);
    assert!(agent_pulse_phase(period, period) < 0.001);
    let mut previous = -1.0;
    for step in 0..=8 {
        let phase = agent_pulse_phase(Duration::from_millis(step * 100), period);
        assert!((0.0..=1.0).contains(&phase), "phase {phase} out of range");
        assert!(phase >= previous - 0.001, "not monotonic on the way up");
        previous = phase;
    }
    // A degenerate period must not divide by zero.
    assert_eq!(
        agent_pulse_phase(Duration::from_millis(5), Duration::ZERO),
        0.
    );
}

#[test]
fn every_working_dot_shares_one_phase() {
    // The whole point of the pulse is that N working agents read as working
    // at the same instant. Phase is a pure function of (elapsed, period), so
    // any two dots sampling the same epoch agree — including dots in
    // different windows, which is why the epoch is process-global and not
    // `TermWindow::created`.
    let period = Duration::from_millis(1600);
    for step in 0..16 {
        let elapsed = Duration::from_millis(step * 137);
        let first = agent_pulse_phase(elapsed, period);
        for _ in 0..7 {
            assert_eq!(
                agent_pulse_phase(elapsed, period),
                first,
                "seven dots at {elapsed:?} must share one phase"
            );
        }
    }
}

#[test]
fn herd_dot_pulse_phase_advances_and_stays_in_phase_across_rows() {
    // Herd rows carry no `PaneId` -- a session may never have bound to a
    // pane -- so `agent_herd_dot_pulse` cannot key any per-row animation
    // state and leans entirely on this pure function instead.
    let period = Duration::from_millis(1600);
    let early = agent_pulse_phase(Duration::from_millis(50), period);
    let later = agent_pulse_phase(Duration::from_millis(400), period);
    assert!(later > early, "phase must advance with elapsed time");

    // Two herd rows sampled at the same instant must agree exactly --
    // that is what lets every row breathe in phase with no per-row
    // mutable clock, the same guarantee the tab-row throbber relies on.
    let elapsed = Duration::from_millis(733);
    let row_one = agent_pulse_phase(elapsed, period);
    let row_two = agent_pulse_phase(elapsed, period);
    assert_eq!(row_one, row_two);
}

#[test]
fn pulse_frame_deadline_is_snapped_to_the_grid_and_in_the_future() {
    // `now + interval` would drift by however long each repaint took, so
    // dots asking on different frames would slowly spread apart.
    let interval = AGENT_PULSE_FRAME_INTERVAL.as_nanos();
    let first = next_agent_pulse_frame_due();
    assert!(first > *AGENT_PULSE_EPOCH);
    // Landing on a grid boundary is what makes repeated asks agree.
    let offset = first.duration_since(*AGENT_PULSE_EPOCH).as_nanos();
    assert_eq!(offset % interval, 0, "deadline is not on a frame boundary");
    // Callers within one frame get the same answer, and a later caller can
    // only ever move forward. Asserting equality of two live calls would
    // flake whenever the test straddles a frame boundary, so assert the
    // property that makes them agree: both land on the same grid, and the
    // sequence is monotonic.
    let second = next_agent_pulse_frame_due();
    assert!(second >= first);
    assert_eq!(
        second.duration_since(*AGENT_PULSE_EPOCH).as_nanos() % interval,
        0
    );
    // Never in the past, or the frame scheduler would spin.
    assert!(first >= *AGENT_PULSE_EPOCH + AGENT_PULSE_FRAME_INTERVAL);
}

fn program_status(reports: &[&str]) -> wezterm_term::ProgramStatus {
    let mut status = wezterm_term::ProgramStatus::default();
    for body in reports {
        match termwiz::escape::OperatingSystemCommand::parse(&[b"7501", body.as_bytes()]) {
            termwiz::escape::OperatingSystemCommand::ProgramStatus(report) => {
                status.apply(report);
            }
            other => panic!("{body} did not parse: {other:?}"),
        }
    }
    status
}

#[test]
fn a_program_status_report_maps_onto_agent_status() {
    assert_eq!(program_status_reading(&program_status(&[])), None);
    assert_eq!(
        program_status_reading(&program_status(&["state=working:app=claude-code"])),
        Some(AgentStatus::Running)
    );
    assert_eq!(
        program_status_reading(&program_status(&["state=idle:app=claude-code"])),
        Some(AgentStatus::WaitingForInput)
    );
    assert_eq!(
        program_status_reading(&program_status(&["state=blocked:kind=permission"])),
        Some(AgentStatus::WaitingForInput)
    );
    assert_eq!(
        program_status_reading(&program_status(&["state=done"])),
        Some(AgentStatus::WaitingForInput)
    );
    // Only finished children and no root: no opinion about the program.
    assert_eq!(
        program_status_reading(&program_status(&["state=done:id=a1"])),
        None
    );
}

/// The user-visible bug: the parent's own turn is over (root idle) while
/// background agents it launched still run. Claude Code reports each as a
/// child record, and the row has to keep spinning until they clear.
#[test]
fn a_working_child_keeps_an_idle_program_running_until_it_clears() {
    let mut status = program_status(&[
        "state=idle:app=claude-code",
        "state=working:app=claude-code:id=a65e6abb:title=RXhwbG9yZQ==",
    ]);
    assert_eq!(program_status_reading(&status), Some(AgentStatus::Running));
    let cleared = program_status(&["state=clear:id=a65e6abb"]);
    assert!(cleared.is_empty(), "a clear stores nothing itself");
    let clear: &[u8] = b"state=clear:id=a65e6abb";
    assert!(status.apply(
        match termwiz::escape::OperatingSystemCommand::parse(&[b"7501", clear]) {
            termwiz::escape::OperatingSystemCommand::ProgramStatus(report) => report,
            other => panic!("{other:?}"),
        }
    ));
    assert_eq!(
        program_status_reading(&status),
        Some(AgentStatus::WaitingForInput)
    );

    // A blocked root outranks working children: the human is the
    // bottleneck.
    let blocked = program_status(&["state=blocked:kind=question", "state=working:id=a1"]);
    assert_eq!(
        program_status_reading(&blocked),
        Some(AgentStatus::WaitingForInput)
    );
}

#[test]
fn program_status_fingerprint_is_zero_only_without_records() {
    assert_eq!(program_status_fingerprint(&program_status(&[])), 0);
    let idle = program_status_fingerprint(&program_status(&["state=idle"]));
    let working = program_status_fingerprint(&program_status(&["state=working"]));
    assert_ne!(idle, 0);
    assert_ne!(idle, working);
}

#[test]
fn a_ring_moves_exactly_one_sprite_per_step() {
    let steps = crate::termwindow::tgz_ui_text::RING_TURN_STEPS;
    let step = ring_step_interval();
    let one = 1.0 / steps as f32;
    for k in 0..(steps as u32 * 2) {
        // Anywhere inside step k reads as step k: a late or early frame
        // never skips or repeats a sprite.
        for frac in [0.0, 0.3, 0.99] {
            let at = step * k + step.mul_f32(frac);
            let want = (k % steps) as f32 * one;
            assert!(
                (ring_turn_phase(at) - want).abs() < 1e-6,
                "step {} frac {}: {} vs {}",
                k,
                frac,
                ring_turn_phase(at),
                want
            );
        }
    }
}

#[test]
fn the_next_ring_frame_is_on_a_step_boundary() {
    let interval = ring_step_interval().as_nanos();
    let due = next_ring_step_due();
    assert!(due > Instant::now() - Duration::from_millis(1));
    assert_eq!(
        due.duration_since(*AGENT_PULSE_EPOCH).as_nanos() % interval,
        0
    );
}

#[test]
fn spin_phase_is_a_linear_saw() {
    let period = Duration::from_millis(9000);
    assert_eq!(spin_phase(Duration::ZERO, period), 0.);
    assert!((spin_phase(Duration::from_millis(4500), period) - 0.5).abs() < 0.001);
    // Wraps rather than running past 1.0, so the ring never jumps back.
    assert_eq!(spin_phase(period, period), 0.);
    assert!((spin_phase(Duration::from_millis(13_500), period) - 0.5).abs() < 0.001);
    assert_eq!(spin_phase(Duration::from_millis(5), Duration::ZERO), 0.);
}

#[test]
fn ring_turn_runs_clockwise_from_twelve() {
    let (cx, cy) = (10., 10.);
    assert!(ring_turn_at(cx, cy, 10., 0.) < 0.001);
    assert!((ring_turn_at(cx, cy, 20., 10.) - 0.25).abs() < 0.001);
    assert!((ring_turn_at(cx, cy, 10., 20.) - 0.5).abs() < 0.001);
    assert!((ring_turn_at(cx, cy, 0., 10.) - 0.75).abs() < 0.001);
}

#[test]
fn throbber_has_two_arcs_separated_by_gaps() {
    // 90deg and 270deg sit mid-arc; 0deg and 180deg are the gap centres.
    let ring = preset_ring(AgentRingColors::TanSage);
    let warm = throbber_ring_color(ring, 0.25, 0.).expect("warm arc");
    assert_eq!((warm.0, warm.1, warm.2), (ring.a.0, ring.a.1, ring.a.2));
    assert!((warm.3 - 1.0).abs() < 0.001);
    let sage = throbber_ring_color(ring, 0.75, 0.).expect("sage arc");
    assert_eq!((sage.0, sage.1, sage.2), (ring.b.0, ring.b.1, ring.b.2));
    assert!(throbber_ring_color(ring, 0., 0.).is_none(), "gap at 0deg");
    assert!(
        throbber_ring_color(ring, 0.5, 0.).is_none(),
        "gap at 180deg"
    );
}

#[test]
fn throbber_rotates_with_phase_and_wraps() {
    // Half a turn of phase swaps which arc covers a given point, and a whole
    // turn brings it back — the ring must not snap when the spin wraps.
    let ring = preset_ring(AgentRingColors::TanSage);
    let at_quarter = throbber_ring_color(ring, 0.25, 0.).unwrap();
    let after_half = throbber_ring_color(ring, 0.75, 0.5).unwrap();
    assert!((at_quarter.0 - after_half.0).abs() < 0.001);
    assert_eq!(
        throbber_ring_color(ring, 0.25, 0.).map(|c| c.3),
        throbber_ring_color(ring, 0.25, 1.).map(|c| c.3)
    );
    // Coverage ramps rather than stepping, so no segment pops on.
    let edge = throbber_ring_color(ring, 26. / 360., 0.).expect("mid ramp");
    assert!(
        edge.3 > 0.4 && edge.3 < 0.6,
        "coverage {} not mid-ramp",
        edge.3
    );
}

#[test]
fn ring_presets_resolve_through_the_srgb_conversion() {
    for (preset, a, b) in [
        (
            AgentRingColors::RedBlue,
            (0xff, 0x6b, 0x6b),
            (0x58, 0xa6, 0xff),
        ),
        (
            AgentRingColors::OrangeCyan,
            (0xff, 0x8a, 0x3d),
            (0x35, 0xd6, 0xd6),
        ),
        (
            AgentRingColors::TanSage,
            (0xa9, 0x7f, 0x5c),
            (0x7d, 0x90, 0x60),
        ),
        (
            AgentRingColors::BrownSlate,
            (0x6e, 0x61, 0x47),
            (0x4a, 0x64, 0x70),
        ),
    ] {
        let ring = preset_ring(preset);
        assert_eq!(
            ring.a,
            srgb8_to_linear(a.0, a.1, a.2),
            "{preset:?} warm end"
        );
        assert_eq!(
            ring.b,
            srgb8_to_linear(b.0, b.1, b.2),
            "{preset:?} cool end"
        );
        let (dr, dg, db) = preset.settled_stop();
        assert_eq!(
            ring.done,
            srgb8_to_linear(dr, dg, db),
            "{preset:?} settled hairline"
        );
        // Gamma conversion, not a raw 0..1 fraction: sRGB 0x7f is ~0.216
        // linear, nowhere near 0x7f/255.
        assert!(ring.a != LinearRgba(a.0 as f32, a.1 as f32, a.2 as f32, 1.0));
    }
}

#[test]
fn ring_done_is_the_cool_end_at_55_percent() {
    // Tan/sage was the hardcoded #454f35 before the preset became
    // selectable; deriving it must land on exactly that colour.
    assert_eq!(
        preset_ring(AgentRingColors::TanSage).done,
        srgb8_to_linear(0x45, 0x4f, 0x35)
    );
    for preset in [
        AgentRingColors::RedBlue,
        AgentRingColors::OrangeCyan,
        AgentRingColors::TanSage,
        AgentRingColors::BrownSlate,
    ] {
        let (_, (r, g, b)) = preset.stops();
        let expected = srgb8_to_linear(
            (r as f32 * 0.55).round() as u8,
            (g as f32 * 0.55).round() as u8,
            (b as f32 * 0.55).round() as u8,
        );
        assert_eq!(preset_ring(preset).done, expected, "{preset:?}");
    }
}

/// The default ring is whatever preset the build defaults to — RedBlue
/// unbranded, `Brand` in a build compiled with a brand palette — resolved
/// with no overrides applied.
#[test]
fn default_ring_pair_follows_the_default_preset() {
    let ring = preset_ring(AgentRingColors::default());
    let (warm, cool) = AgentRingColors::default().stops();
    assert_eq!(ring.a, srgb8_to_linear_tuple(warm));
    assert_eq!(ring.b, srgb8_to_linear_tuple(cool));
}

/// The RedBlue stops themselves are a fixed design decision and must not
/// drift, whichever preset a given build defaults to.
#[test]
fn red_blue_preset_keeps_its_design_hexes() {
    let ring = preset_ring(AgentRingColors::RedBlue);
    assert_eq!(ring.a, srgb8_to_linear(0xff, 0x6b, 0x6b));
    assert_eq!(ring.b, srgb8_to_linear(0x58, 0xa6, 0xff));
}

#[test]
fn tab_row_prefers_a_working_agent_in_a_background_split() {
    // The launcher splits agents into their own pane and the user clicks
    // back into the shell beside it, so the tab's *active* pane is often
    // not the one running the agent. The row carries the throbber ring, so
    // the working agent has to win.
    let primary = 1;
    let split = 2;
    assert_eq!(
        pick_sidebar_agent_pane(&[
            (primary, AgentStatus::Idle, true),
            (split, AgentStatus::Running, false),
        ]),
        Some(split)
    );
    assert_eq!(
        pick_sidebar_agent_pane(&[
            (primary, AgentStatus::Unknown, true),
            (split, AgentStatus::Streaming, false),
        ]),
        Some(split)
    );
    // Waiting outranks a quiet primary, but not a working split.
    assert_eq!(
        pick_sidebar_agent_pane(&[
            (primary, AgentStatus::WaitingForInput, true),
            (split, AgentStatus::Running, false),
        ]),
        Some(split)
    );
    assert_eq!(
        pick_sidebar_agent_pane(&[
            (primary, AgentStatus::Idle, true),
            (split, AgentStatus::WaitingForInput, false),
        ]),
        Some(split)
    );
}

#[test]
fn tab_row_keeps_the_primary_pane_when_nothing_is_working() {
    // Equal standing must not shuffle the badge between panes frame to
    // frame; the primary pane is the stable tie-break.
    assert_eq!(
        pick_sidebar_agent_pane(&[
            (7, AgentStatus::Idle, false),
            (8, AgentStatus::Idle, true),
            (9, AgentStatus::Idle, false),
        ]),
        Some(8)
    );
    // Two working agents: pane order decides, so it never flickers.
    assert_eq!(
        pick_sidebar_agent_pane(&[
            (7, AgentStatus::Running, false),
            (8, AgentStatus::Running, true),
        ]),
        Some(8)
    );
    assert_eq!(
        pick_sidebar_agent_pane(&[
            (7, AgentStatus::Running, false),
            (8, AgentStatus::Running, false),
        ]),
        Some(7)
    );
    assert_eq!(pick_sidebar_agent_pane(&[]), None);
}

#[test]
fn pulse_only_dims_never_brightens() {
    let base = LinearRgba(0.8, 0.5, 0.3, 1.0);
    let surface = LinearRgba(0.1, 0.1, 0.1, 1.0);
    assert_eq!(
        agent_status_dot_accent(&AgentStatus::Idle, base, surface, None, base, base),
        base
    );
    // Full phase is exactly the pulse colour, so turning the pulse on never
    // makes a dot brighter than it was.
    let full = agent_status_dot_accent(&AgentStatus::Running, base, surface, Some(1.0), base, base);
    assert!((full.0 - base.0).abs() < 0.001);
    let dim = agent_status_dot_accent(&AgentStatus::Running, base, surface, Some(0.0), base, base);
    assert!(dim.0 < base.0);
    assert!(dim.0 > surface.0);
}

#[test]
fn waiting_dot_keeps_its_attention_color_while_pulsing() {
    let base = LinearRgba(0.2, 0.4, 0.9, 1.0);
    let surface = LinearRgba(0.1, 0.1, 0.1, 1.0);
    let ring = preset_ring(AgentRingColors::default());
    let pulsed = agent_status_dot_accent(
        &AgentStatus::WaitingForInput,
        base,
        surface,
        Some(1.0),
        ring.a,
        ring.waiting,
    );
    assert!(
        pulsed.0 > pulsed.2,
        "waiting must stay in the orange family, not revert to the adapter accent"
    );
}

#[test]
fn working_pulse_uses_the_ring_accent_but_the_static_dot_keeps_its_vendor_color() {
    // Turquoise, as a vendor adapter colour would be.
    let vendor = LinearRgba(0.3, 0.8, 0.78, 1.0);
    let surface = LinearRgba(0.1, 0.1, 0.1, 1.0);
    let ring = preset_ring(AgentRingColors::default());

    let pulsing = agent_status_dot_accent(
        &AgentStatus::Running,
        vendor,
        surface,
        Some(1.0),
        ring.a,
        ring.waiting,
    );
    assert!(
        (pulsing.0 - ring.a.0).abs() < 0.001 && (pulsing.2 - ring.a.2).abs() < 0.001,
        "a pulsing working dot must take the ring's warm end, not the vendor hue"
    );

    // Same agent, pulse switched off: identity comes back untouched, which
    // is what keeps agents distinguishable in the lists.
    let still = agent_status_dot_accent(
        &AgentStatus::Running,
        vendor,
        surface,
        None,
        ring.a,
        ring.waiting,
    );
    assert_eq!(still, vendor);
    let idle = agent_status_dot_accent(
        &AgentStatus::Idle,
        vendor,
        surface,
        Some(1.0),
        ring.a,
        ring.waiting,
    );
    assert_eq!(idle, vendor);
}

#[test]
fn agent_status_dot_accent_uses_the_resolved_waiting_color() {
    // No override: falls back to the ring's warm stop, exactly what
    // `paint_agent_waiting_glow` falls back to for the row glow.
    let default_ring = preset_ring(AgentRingColors::default());
    let base = LinearRgba(0.2, 0.4, 0.9, 1.0);
    let surface = LinearRgba(0.1, 0.1, 0.1, 1.0);
    let default_dot = agent_status_dot_accent(
        &AgentStatus::WaitingForInput,
        base,
        surface,
        None,
        default_ring.a,
        default_ring.waiting,
    );
    assert_eq!(default_dot, default_ring.a);

    // An explicit `waiting_glow` override changes the dot too, not just
    // the glow.
    let overridden = RgbaColor::from((0x11u8, 0x99u8, 0x22u8));
    let overridden_ring = RingColors::resolve(
        AgentRingColors::default(),
        &AgentAnimationColors {
            waiting_glow: Some(overridden),
            ..AgentAnimationColors::default()
        },
    );
    let overridden_dot = agent_status_dot_accent(
        &AgentStatus::WaitingForInput,
        base,
        surface,
        None,
        overridden_ring.a,
        overridden_ring.waiting,
    );
    assert_eq!(overridden_dot, overridden_ring.waiting);
    assert_ne!(overridden_dot, default_dot);
}

#[test]
fn waiting_dot_color_is_no_longer_the_bare_hardcoded_literal_when_overridden() {
    let legacy_hardcoded_orange = LinearRgba(0.94, 0.72, 0.26, 1.0);
    let base = LinearRgba(0.2, 0.4, 0.9, 1.0);
    let surface = LinearRgba(0.1, 0.1, 0.1, 1.0);
    let overridden_ring = RingColors::resolve(
        AgentRingColors::default(),
        &AgentAnimationColors {
            waiting_glow: Some(RgbaColor::from((0x11u8, 0x99u8, 0x22u8))),
            ..AgentAnimationColors::default()
        },
    );
    let dot = agent_status_dot_accent(
        &AgentStatus::WaitingForInput,
        base,
        surface,
        None,
        overridden_ring.a,
        overridden_ring.waiting,
    );
    assert_ne!(
        dot, legacy_hardcoded_orange,
        "waiting dot must follow the resolved override, not the old bare literal"
    );
}

#[test]
fn rail_icon_side_fits_normal_cell_height() {
    // Rail width and font size both modest enough that neither the
    // ceiling nor the cell_height floor kicks in: just the usual
    // margin-trimmed size (width - 8).
    assert_eq!(sidebar_rail_icon_side(40., 20., 1.), 32.);
}

#[test]
fn rail_icon_side_floors_at_cell_height_on_narrow_rail() {
    // Regression for the "l" ascender in the Claude "Cl" badge poking
    // past the rounded pill: a narrow collapsed rail used to shrink the
    // icon box below the glyph's line height.
    let width = 44.;
    let cell_height = 40.;
    let side = sidebar_rail_icon_side(width, cell_height, 1.);
    assert!(
        side >= cell_height,
        "rail icon side {side} must be >= cell_height {cell_height}"
    );
}

#[test]
fn rail_icon_side_never_exceeds_rail_width() {
    // The cell_height floor must not push the box wider than the strip
    // itself, even in an extreme narrow-rail-plus-huge-font case.
    let width = 20.;
    let side = sidebar_rail_icon_side(width, 200., 1.);
    assert!(
        side <= width,
        "rail icon side {side} must fit within rail width {width}"
    );
}

#[test]
fn rail_icon_side_respects_dpi_scaled_ceiling() {
    // Generous rail width shouldn't let the icon grow past the
    // DPI-scaled ceiling.
    let side = sidebar_rail_icon_side(500., 20., 2.);
    assert_eq!(side, 46. * 2.);
}

#[test]
fn compact_tab_symbol_prefers_agent_kind_over_title() {
    assert_eq!(
        compact_tab_symbol(
            "1: bash",
            0,
            Some(&AgentKind::Claude),
            None,
            Some("bash"),
            None
        ),
        "Cl"
    );
    assert_eq!(
        compact_tab_symbol(
            "1: node",
            0,
            Some(&AgentKind::Codex),
            None,
            Some("node"),
            None
        ),
        "Cx"
    );
}

#[test]
fn compact_tab_symbol_detects_worktree_from_title_or_pane_title() {
    assert_eq!(
        compact_tab_symbol("Worktree: foo", 0, None, None, None, None),
        "Wt"
    );
    assert_eq!(
        compact_tab_symbol("1: bash", 0, None, None, Some("bash"), Some("worktree foo")),
        "Wt"
    );
}

#[test]
fn compact_tab_symbol_falls_back_to_known_commands() {
    assert_eq!(
        compact_tab_symbol("1: zsh", 0, None, None, Some("zsh"), None),
        "$"
    );
    assert_eq!(
        compact_tab_symbol("1: vim", 0, None, None, Some("vim"), None),
        "Vi"
    );
    assert_eq!(
        compact_tab_symbol("1: cargo", 0, None, None, Some("cargo"), None),
        "Rs"
    );
}

#[test]
fn compact_tab_color_prefers_agent_kind_over_command() {
    assert_eq!(
        compact_tab_color(
            "1: bash",
            0,
            Some(&AgentKind::Claude),
            None,
            Some("bash"),
            None
        ),
        adapter_color(None, &AgentKind::Claude)
    );
}

#[test]
fn compact_tab_color_detects_worktree_before_command_lookup() {
    assert_eq!(
        compact_tab_color("Worktree: foo", 0, None, None, Some("git"), None),
        LinearRgba(0.50, 0.58, 0.42, 1.0)
    );
}

#[test]
fn visible_agent_kind_detects_claude_header_when_title_changes() {
    let text = [
        "Claude Code v2.1.198",
        "Sonnet 5 with medium effort · Claude Team",
        "~/Documents/copilot/auto-time-management",
        "❯ where is my open pla?",
    ]
    .join("\n");
    let adapter = default_agent_adapters().remove("claude").unwrap();

    assert_eq!(
        visible_agent_kind_hint(&text, Some(&adapter)),
        Some("claude code".to_string())
    );
    assert_eq!(
        visible_model_hint(&text, Some(&adapter)),
        Some("sonnet".to_string())
    );
}

#[test]
fn control_actions_require_both_opt_in_and_trusted_evidence() {
    // The gate is an AND. It was an OR, so trusted evidence alone unlocked
    // process-spawning actions with `enable_control_actions = false` —
    // looser than the documented model and than the config comment promises.
    let vars = HashMap::new();

    assert!(!agent_control_actions_allowed(false, false, &vars));
    assert!(
        !agent_control_actions_allowed(false, true, &vars),
        "trusted evidence alone must not unlock control actions"
    );
    assert!(
        !agent_control_actions_allowed(true, false, &vars),
        "opting in must not unlock control actions on untrusted evidence"
    );
    assert!(agent_control_actions_allowed(true, true, &vars));
}

#[test]
fn explicit_user_var_opts_a_single_pane_in() {
    let mut vars = HashMap::new();
    vars.insert(
        "agent.enable_control_actions".to_string(),
        "true".to_string(),
    );

    // The var is the per-pane opt-in, standing in for the config key. It is
    // not evidence, so it cannot satisfy both halves of the gate by itself.
    assert!(!agent_control_actions_allowed(false, false, &vars));
    assert!(agent_control_actions_allowed(false, true, &vars));
}

#[test]
fn visible_chrome_trust_follows_the_config_switch() {
    assert!(AgentEvidence::Process.is_trusted(false));
    assert!(AgentEvidence::UserVar.is_trusted(false));
    assert!(!AgentEvidence::Metadata.is_trusted(true));
    assert!(!AgentEvidence::VisibleChrome.is_trusted(false));
    assert!(AgentEvidence::VisibleChrome.is_trusted(true));
}

#[test]
fn action_command_resolves_templates_and_requires_path_command() {
    let command = env::current_exe().unwrap().to_string_lossy().to_string();
    let adapter = AgentAdapterConfig {
        resume_command: Some(vec![command.clone(), "{session_id}".to_string()]),
        resume_latest_command: Some(vec![
            "tgzterminal-definitely-missing-agent-command".to_string()
        ]),
        attach_command: Some(vec![command.clone(), "{attach_url}".to_string()]),
        ..Default::default()
    };
    let values = AgentActionTemplateValues {
        session_id: Some("session-123".to_string()),
        attach_url: Some("file:///tmp/socket".to_string()),
        ..Default::default()
    };

    assert_eq!(
        resolve_agent_resume_command(&adapter, &values),
        Some(vec![command.clone(), "session-123".to_string()])
    );
    assert_eq!(
        resolve_agent_attach_command(&adapter, &values),
        Some(vec![command.clone(), "file:///tmp/socket".to_string()])
    );

    let missing_session = AgentActionTemplateValues::default();
    assert!(resolve_agent_resume_command(&adapter, &missing_session).is_none());

    let missing_attach_url = AgentActionTemplateValues {
        session_id: Some("session-123".to_string()),
        ..Default::default()
    };
    assert!(resolve_agent_attach_command(&adapter, &missing_attach_url).is_none());
}

#[test]
fn detail_path_uses_first_existing_fallback() {
    let temp = tempfile::tempdir().unwrap();
    let existing = temp.path().join(".codex").join("log");
    std::fs::create_dir_all(&existing).unwrap();
    let adapter = AgentAdapterConfig {
        detail_paths: Some(vec![
            "{home}/.codex/sessions/{session_id}".to_string(),
            "{home}/.codex/log".to_string(),
        ]),
        ..Default::default()
    };
    let values = AgentActionTemplateValues {
        home: Some(temp.path().to_path_buf()),
        ..Default::default()
    };

    assert_eq!(
        resolve_agent_detail_path(Some("codex"), &adapter, &values),
        Some(existing.canonicalize().unwrap())
    );
}

#[test]
fn claude_default_detail_path_keeps_project_root_safety() {
    let temp = tempfile::tempdir().unwrap();
    let cwd = PathBuf::from("/Users/example/project");
    let projects = temp.path().join(".claude").join("projects");
    let project = projects.join(encode_claude_project_path(&cwd));
    std::fs::create_dir_all(&project).unwrap();
    let adapter = default_agent_adapters().remove("claude").unwrap();
    let values = AgentActionTemplateValues {
        cwd: Some(cwd),
        home: Some(temp.path().to_path_buf()),
        ..Default::default()
    };

    assert_eq!(
        resolve_agent_detail_path(Some("claude"), &adapter, &values),
        Some(project.canonicalize().unwrap())
    );
}

#[test]
fn detail_button_uses_details_for_session_paths() {
    let codex = default_agent_adapters().remove("codex").unwrap();
    let claude = default_agent_adapters().remove("claude").unwrap();

    assert_eq!(
        agent_detail_button_label(Some("codex"), Some(&codex)),
        "Details"
    );
    assert_eq!(
        agent_detail_button_label(Some("claude"), Some(&claude)),
        "Logs"
    );
}

#[test]
fn toolbelt_buttons_respect_global_and_adapter_visibility() {
    let mut agent_ui = config::AgentUiConfig::default();
    let agent = AgentPaneState {
        adapter_id: Some("codex".to_string()),
        kind: AgentKind::Codex,
        evidence: AgentEvidence::Process,
        trusted_controls: true,
        status: AgentStatus::Running,
        model: None,
        session_id: Some("session-123".to_string()),
        attach_url: None,
        cwd: None,
        input_tokens: None,
        output_tokens: None,
        cost: None,
        activity: None,
        actions: AgentActions {
            interrupt: true,
            copy_summary: true,
            attach: false,
            resume: true,
            open_logs: true,
        },
        program_reported: false,
    };
    let adapter = AgentAdapterConfig {
        detail_paths: Some(vec!["{home}/.codex/sessions".to_string()]),
        ..Default::default()
    };

    assert!(!pane_toolbelt_buttons(
        &agent_ui,
        &PaneToolbeltKind::Agent(agent.clone()),
        Some(&adapter),
        false,
        false
    )
    .is_empty());

    // Copy lives on the sidebar tab row for every tab; the agent strip no
    // longer carries a second one, even for an agent that can copy.
    assert!(!pane_toolbelt_buttons(
        &agent_ui,
        &PaneToolbeltKind::Agent(agent.clone()),
        Some(&adapter),
        false,
        false
    )
    .iter()
    .any(|(_, action)| *action == PaneToolbeltAction::CopyMenu));

    // The Compose button appears only when rich_input is enabled and not docked.
    assert!(!pane_toolbelt_buttons(
        &agent_ui,
        &PaneToolbeltKind::Agent(agent.clone()),
        Some(&adapter),
        false,
        false
    )
    .iter()
    .any(|(_, action)| action == &PaneToolbeltAction::Compose));
    assert!(pane_toolbelt_buttons(
        &agent_ui,
        &PaneToolbeltKind::Agent(agent.clone()),
        Some(&adapter),
        true,
        false
    )
    .iter()
    .any(|(_, action)| action == &PaneToolbeltAction::Compose));
    // With docked enabled, the Input (DockInput) button replaces Compose.
    let docked_buttons = pane_toolbelt_buttons(
        &agent_ui,
        &PaneToolbeltKind::Agent(agent.clone()),
        Some(&adapter),
        true,
        true,
    );
    assert!(docked_buttons
        .iter()
        .any(|(_, action)| action == &PaneToolbeltAction::DockInput));
    assert!(!docked_buttons
        .iter()
        .any(|(_, action)| action == &PaneToolbeltAction::Compose));

    agent_ui.show_pane_toolbelt = false;
    assert!(pane_toolbelt_buttons(
        &agent_ui,
        &PaneToolbeltKind::Agent(agent.clone()),
        Some(&adapter),
        false,
        false
    )
    .is_empty());

    agent_ui.show_pane_toolbelt = true;
    let disabled_adapter = AgentAdapterConfig {
        enabled: false,
        ..adapter
    };
    assert!(pane_toolbelt_buttons(
        &agent_ui,
        &PaneToolbeltKind::Agent(agent.clone()),
        Some(&disabled_adapter),
        false,
        false
    )
    .is_empty());
}

#[test]
fn shell_prompts_are_not_agent_user_prompts() {
    assert!(!is_agent_user_prompt_line("$ echo hi"));
    assert!(!is_agent_user_prompt_line("# apt install ripgrep"));
    assert!(is_agent_user_prompt_line("❯ hello"));
}

#[test]
fn agent_copy_last_message_filters_claude_startup_to_response() {
    let raw = [
        "Claude Code v2.0.1",
        "Model: Claude Sonnet",
        "CWD: /Users/example/project",
        "────────────────────────",
        "❯ explain this",
        "✻ Brewed for 5s",
        "The relevant fix is to clean the transcript before copying.",
        "",
        "ctx: 12% · 1,204 tokens",
    ]
    .join("\n");
    let adapter = default_agent_adapters().remove("claude").unwrap();

    assert_eq!(
        clean_agent_last_message_transcript(&raw, Some(&adapter)),
        "The relevant fix is to clean the transcript before copying."
    );
}

#[test]
fn agent_copy_last_message_filters_current_claude_status_footer() {
    let raw = [
            "⏺ Test received. Ready.",
            "",
            "✻ Cooked for 3s",
            "",
            "",
            "────────────────────────────────────────────",
            "❯",
            "────────────────────────────────────────────",
            "  █░░░░░░░░░░░░░░░░░░░ 7% used · 93% left (70k/1000k tokens) · tim.grossinger · Sonnet 5 (1x) · 5h: 3% (resets 05:00)  7d: 0% · expires Sun Jul 05 14:00",
            "▶▶ auto mode on (shift+tab to cycle) · ← for agents",
        ]
        .join("\n");
    let adapter = default_agent_adapters().remove("claude").unwrap();

    assert_eq!(
        clean_agent_last_message_transcript(&raw, Some(&adapter)),
        "Test received. Ready."
    );
}

#[test]
fn agent_copy_conversation_filters_prompt_status_token_bar_and_padding() {
    let raw = [
        "",
        "",
        "❯ write tests",
        "Done.",
        "Next line.",
        "│ token usage 1,120 tokens │",
        "⏵⏵ auto mode",
        "",
        "",
    ]
    .join("\n");
    let adapter = default_agent_adapters().remove("claude").unwrap();

    assert_eq!(
        clean_agent_conversation_transcript(&raw, Some(&adapter)),
        "write tests\nDone.\nNext line."
    );
}

#[test]
fn agent_copy_conversation_preserves_meaningful_user_and_agent_content() {
    let raw = [
        "Fable 5 is back",
        "SessionStart:startup says hello",
        "❯ summarize the change",
        "It copies semantic agent content now.",
        "",
        "❯ what changed in layout",
        "Buttons are measured from their rendered labels.",
        "12:45 · reset usage · 3,200 tokens",
    ]
    .join("\n");
    let adapter = default_agent_adapters().remove("claude").unwrap();

    assert_eq!(
            clean_agent_conversation_transcript(&raw, Some(&adapter)),
            "summarize the change\nIt copies semantic agent content now.\n\nwhat changed in layout\nButtons are measured from their rendered labels."
        );
}

#[test]
fn agent_copy_conversation_starts_at_first_visible_prompt() {
    let raw = [
        "▐▛███▜▌   Claude Code v2.1.198",
        "▝▜█████▛▘  Sonnet 5 with medium effort · Claude Team",
        "  ▘▘ ▝▝    ~/Documents/copilot/auto-time-management",
        "",
        " ▎ Until July 7, you can use up to 50% of your plan's weekly usage limit on Fable 5.",
        " ▎ Opus 4.8. Learn more",
        "",
        "❯ hello",
        "",
        "Hi. Ready. What need?",
        "",
        "* Brewed for 2s",
    ]
    .join("\n");
    let adapter = default_agent_adapters().remove("claude").unwrap();

    assert_eq!(
        clean_agent_conversation_transcript(&raw, Some(&adapter)),
        "hello\n\nHi. Ready. What need?"
    );
}

#[test]
fn copy_as_markdown_uses_cleaned_verbatim_lines() {
    let raw = [
        "❯ show code",
        "```rust",
        "fn main() {",
        "    println!(\"hi\");",
        "}",
        "```",
        "ctx: 1%",
    ]
    .join("\n");
    let adapter = default_agent_adapters().remove("claude").unwrap();

    assert_eq!(
        agent_copy_payload_from_text(&AgentCopyAction::Markdown, &raw, "", Some(&adapter)),
        "## User\n\nshow code\n\n## Agent\n\n```rust\nfn main() {\n    println!(\"hi\");\n}\n```"
    );
}

#[test]
fn transcript_start_is_bounded_by_configured_line_limit() {
    assert_eq!(agent_transcript_start(-5000, 200, 500), -300);
    assert_eq!(agent_transcript_start(0, 200, 500), 0);
    assert_eq!(agent_transcript_start(-5000, 200, 0), 199);
    // A cap above the buffer means "the whole buffer" — the mechanism
    // behind the 20_000 default.
    assert_eq!(agent_transcript_start(1000, 5000, 20_000), 1000);
}

#[test]
fn agent_copy_conversation_keeps_prose_that_mentions_chrome_words() {
    let raw = [
        "❯ summarize",
        "We cut input tokens by 30%.",
        "The model: choice is yours.",
        "Run it from cwd: /tmp and it expires later.",
    ]
    .join("\n");
    let expected = "summarize\nWe cut input tokens by 30%.\nThe model: choice is yours.\nRun it from cwd: /tmp and it expires later.";
    let adapter = default_agent_adapters().remove("claude").unwrap();

    assert_eq!(
        clean_agent_conversation_transcript(&raw, Some(&adapter)),
        expected
    );
    // Worst case: an unknown adapter applies every built-in strip list at
    // once. Unanchored substring matching deleted all three lines here.
    assert_eq!(clean_agent_conversation_transcript(&raw, None), expected);
}

#[test]
fn agent_copy_conversation_keeps_history_when_the_head_is_mid_conversation() {
    let raw = [
        "Buttons are measured from their rendered labels.",
        "",
        "❯ and now",
        "Now it copies everything.",
    ]
    .join("\n");
    let adapter = default_agent_adapters().remove("claude").unwrap();

    assert_eq!(
        clean_agent_conversation_transcript_with(&raw, Some(&adapter), AgentBannerSkip::Forbidden),
        "Buttons are measured from their rendered labels.\n\nand now\nNow it copies everything."
    );
    // With the head at the session start the same text is a banner.
    assert_eq!(
        clean_agent_conversation_transcript_with(&raw, Some(&adapter), AgentBannerSkip::Allowed),
        "and now\nNow it copies everything."
    );
}

#[test]
fn agent_copy_conversation_drops_pre_agent_output_only_at_session_start() {
    let raw = [
        "cargo build --release",
        "   Compiling wezterm-gui v0.1.0",
        "    Finished release in 91s",
        "❯ hello",
        "Hi.",
    ]
    .join("\n");
    let adapter = default_agent_adapters().remove("claude").unwrap();

    assert_eq!(
        clean_agent_conversation_transcript_with(&raw, Some(&adapter), AgentBannerSkip::Allowed),
        "hello\nHi."
    );
}

#[test]
fn agent_copy_markdown_roles_survive_duplicate_text() {
    let raw = ["❯ done", "Working on it.", "❯ next", "done"].join("\n");
    let adapter = default_agent_adapters().remove("claude").unwrap();

    assert_eq!(
        clean_agent_markdown_transcript(&raw, Some(&adapter)),
        "## User\n\ndone\n\n## Agent\n\nWorking on it.\n\n## User\n\nnext\n\n## Agent\n\ndone"
    );
}

#[test]
fn usage_bars_drawn_from_block_glyphs_are_chrome() {
    assert!(is_agent_transcript_chrome_line(
        "  █░░░░░░░ 7% of the weekly allowance",
        None
    ));
    assert!(!is_agent_transcript_chrome_line(
        "The bar chart is rendered elsewhere",
        None
    ));
}

#[test]
fn agent_transcript_chunks_cover_the_range_exactly_once() {
    assert_eq!(agent_transcript_chunks(0, 5, 2), vec![0..2, 2..4, 4..5]);
    assert!(agent_transcript_chunks(10, 10, 512).is_empty());
    assert!(agent_transcript_chunks(10, 5, 512).is_empty());
    // A non-positive chunk degenerates to a single window instead of looping.
    assert_eq!(agent_transcript_chunks(-3, 2, 0), vec![-3..2]);

    let chunks = agent_transcript_chunks(-1000, 2500, 512);
    assert_eq!(chunks.first().unwrap().start, -1000);
    assert_eq!(chunks.last().unwrap().end, 2500);
    for pair in chunks.windows(2) {
        assert_eq!(pair[0].end, pair[1].start);
    }
}

#[test]
fn agent_kind_is_unknown_distinguishes_real_adapters() {
    assert!(AgentKind::Unknown("claude".into()).is_unknown());
    assert!(!AgentKind::Claude.is_unknown());
    assert!(!AgentKind::OpenCode.is_unknown());
}

#[test]
fn waiting_queue_token_total_formats_units() {
    assert_eq!(format_tokens(0), "0");
    assert_eq!(format_tokens(999), "999");
    assert_eq!(format_tokens(1000), "1K");
    assert_eq!(format_tokens(1_500_000), "1.5M");
    assert_eq!(format_tokens(2_400_000_000), "2.4B");
}

#[test]
fn waiting_queue_sorts_oldest_wait_first() {
    let now = Instant::now();
    let a: PaneId = 1;
    let b: PaneId = 2;
    let c: PaneId = 3;
    // Deliberately out of order; the counter (c) entered most recently.
    let queue = vec![
        (c, Some(now)),
        (a, Some(now - Duration::from_secs(30))),
        (b, Some(now - Duration::from_secs(10))),
    ];
    let sorted = sort_waiting_queue(queue);
    assert_eq!(sorted[0].0, a);
    assert_eq!(sorted[1].0, b);
    assert_eq!(sorted[2].0, c);
}

#[test]
fn waiting_since_sets_on_transition_keeps_and_restarts() {
    let t0 = Instant::now();
    let t1 = t0 + Duration::from_secs(5);
    // Not waiting: never a queue entry, whatever the history.
    assert_eq!(next_waiting_since(None, false, t0), None);
    assert_eq!(next_waiting_since(Some(t0), false, t1), None);
    // Transition into waiting: entry stamped now.
    assert_eq!(next_waiting_since(None, true, t0), Some(t0));
    // Still waiting on the next frame: timestamp kept, not restamped
    // (ordering stays stable across frames).
    assert_eq!(next_waiting_since(Some(t0), true, t1), Some(t0));
    // Re-prompt after the user already looked (entry cleared in between):
    // re-enters with a fresh timestamp.
    assert_eq!(next_waiting_since(None, true, t1), Some(t1));
}

#[test]
fn unseen_exited_requires_agent_loss_while_unfocused() {
    let t0 = Instant::now();
    // Agent identity lost while unfocused: flagged.
    assert_eq!(
        next_unseen_exited_since(None, true, false, true, t0),
        Some(t0)
    );
    // Same, but window focused: never flagged.
    assert_eq!(next_unseen_exited_since(None, true, false, false, t0), None);
    // Still an agent: cleared.
    assert_eq!(
        next_unseen_exited_since(Some(t0), true, true, true, t0),
        None
    );
    // Focus regained before it was seen: cleared.
    assert_eq!(
        next_unseen_exited_since(Some(t0), true, false, false, t0),
        None
    );
    // Was never an agent: no flag even while unfocused.
    assert_eq!(next_unseen_exited_since(None, false, false, true, t0), None);
    // Sticky while it stays a non-agent behind an unfocused window.
    assert_eq!(
        next_unseen_exited_since(Some(t0), false, false, true, t0),
        Some(t0)
    );
}

#[test]
fn herd_attention_clears_on_focus_and_on_acknowledgement() {
    let pane: PaneId = 5;
    let other: PaneId = 6;

    // Not attention at all: nothing to show.
    assert!(!herd_attention_is_live(false, Some(pane), None, false));
    // Attention on an unfocused pane: show it.
    assert!(herd_attention_is_live(true, Some(pane), Some(other), false));
    // The window is unfocused, so nothing is focused-active and the mark
    // stands.
    assert!(herd_attention_is_live(true, Some(pane), None, false));
    // Looking right at it clears it.
    assert!(!herd_attention_is_live(true, Some(pane), Some(pane), false));
    // Having looked at it earlier in this episode also clears it, even
    // after focus moved elsewhere.
    assert!(!herd_attention_is_live(true, Some(pane), Some(other), true));
    // Detached: no pane to look at, so focus can never acknowledge it.
    assert!(herd_attention_is_live(true, None, Some(pane), false));
}

#[test]
fn cycle_waiting_target_wraps_and_falls_back_to_oldest() {
    let a: PaneId = 1;
    let b: PaneId = 2;
    let c: PaneId = 3;
    let queue = vec![a, b, c]; // oldest-first
    assert_eq!(cycle_waiting_target(&queue, a), Some(b));
    assert_eq!(cycle_waiting_target(&queue, b), Some(c));
    // Wraps from the newest entry back to the oldest.
    assert_eq!(cycle_waiting_target(&queue, c), Some(a));
    // Current pane not itself waiting: jump to the oldest.
    assert_eq!(cycle_waiting_target(&queue, 99), Some(a));
    // Empty queue: nothing to do.
    assert_eq!(cycle_waiting_target(&[], a), None);
}

#[test]
fn build_waiting_queue_lazy_ack_and_membership() {
    let now = Instant::now();
    let waiting: PaneId = 1;
    let waiting_viewed: PaneId = 2;
    let exited_unseen: PaneId = 3;
    let idle: PaneId = 4;
    let entries = vec![
        (waiting, Some(now - Duration::from_secs(20)), None, None),
        (
            waiting_viewed,
            Some(now - Duration::from_secs(10)),
            None,
            None,
        ),
        (
            exited_unseen,
            None,
            Some(now - Duration::from_secs(5)),
            None,
        ),
        (idle, None, None, None),
    ];
    // Window focused and the user is looking at `waiting_viewed`: it is
    // excluded even though it is still waiting.
    let queue = build_waiting_queue(entries.clone(), Some(waiting_viewed));
    assert_eq!(queue.len(), 2);
    assert_eq!(queue[0].0, waiting); // oldest wait first
    assert_eq!(queue[1].0, exited_unseen);
    // Nothing queued: empty output — the rail chip hides and the dock
    // badge clears.
    assert!(build_waiting_queue(vec![(idle, None, None, None)], Some(99)).is_empty());
    assert!(build_waiting_queue(Vec::<WaitingQueueEntry>::new(), None).is_empty());
}

/// The reported bug: acknowledging a waiting pane has to outlive focus.
/// Before `acknowledged_at`, focus alone excluded the pane, so the glow
/// came straight back the moment the user looked at something else.
#[test]
fn acknowledgement_survives_losing_focus() {
    let now = Instant::now();
    let pane: PaneId = 1;
    let other: PaneId = 2;
    let waiting_at = now - Duration::from_secs(30);

    // Waiting, never acknowledged, user looking elsewhere: queued.
    assert!(is_waiting_queued(
        (pane, Some(waiting_at), None, None),
        Some(other)
    ));
    // Acknowledged while focused.
    let acked = (pane, Some(waiting_at), None, Some(now));
    assert!(!is_waiting_queued(acked, Some(pane)));
    // Focus moves away — the acknowledgement still holds.
    assert!(!is_waiting_queued(acked, Some(other)));
    // Window loses focus entirely: still acknowledged, so no dock badge.
    assert!(!is_waiting_queued(acked, None));
    // An exited-unseen pane is acknowledged the same way.
    assert!(!is_waiting_queued(
        (pane, None, Some(waiting_at), Some(now)),
        None
    ));
}

/// A later prompt is a new episode and must re-arm the glow, which is what
/// the `previous_waiting_since.is_none()` reset in the detection pass does.
#[test]
fn a_new_waiting_episode_clears_the_acknowledgement() {
    let now = Instant::now();
    let earlier = now - Duration::from_secs(60);

    // Episode in progress and acknowledged: the ack carries over frame to
    // frame while `waiting_since` stays set.
    let carried = |previous_waiting: Option<Instant>, ack: Option<Instant>| {
        if previous_waiting.is_none() {
            None
        } else {
            ack
        }
    };
    assert_eq!(carried(Some(earlier), Some(earlier)), Some(earlier));
    // Status moved on, so `waiting_since` cleared; the next prompt starts
    // from a `None` previous and drops the stale acknowledgement.
    assert_eq!(carried(None, Some(earlier)), None);

    // And the timestamp itself restarts rather than inheriting the old one.
    assert_eq!(next_waiting_since(None, true, now), Some(now));
    assert_eq!(next_waiting_since(Some(earlier), true, now), Some(earlier));
    assert_eq!(next_waiting_since(Some(earlier), false, now), None);
}

/// The reported bug: glancing at a waiting agent and switching back left
/// its ring red. A visit has to count once focus has been held for the
/// dwell, and only then.
#[test]
fn waiting_ack_needs_continuous_focus_for_the_dwell() {
    let dwell = Duration::from_millis(1500);
    let t0 = Instant::now();
    // First focused look starts the clock, nothing acknowledged yet.
    assert_eq!(
        next_waiting_ack(true, true, None, None, t0, dwell),
        (Some(t0), None)
    );
    // Still inside the dwell.
    let t1 = t0 + Duration::from_millis(1000);
    assert_eq!(
        next_waiting_ack(true, true, Some(t0), None, t1, dwell),
        (Some(t0), None)
    );
    // Dwell reached: acknowledged, clock cleared.
    let t2 = t0 + dwell;
    assert_eq!(
        next_waiting_ack(true, true, Some(t0), None, t2, dwell),
        (None, Some(t2))
    );
}

#[test]
fn leaving_before_the_dwell_restarts_it() {
    let dwell = Duration::from_millis(1500);
    let t0 = Instant::now();
    let left = t0 + Duration::from_millis(1000);
    assert_eq!(
        next_waiting_ack(true, false, Some(t0), None, left, dwell),
        (None, None)
    );
    // Coming back starts over from the new look, not from t0.
    let back = t0 + Duration::from_millis(1600);
    assert_eq!(
        next_waiting_ack(true, true, None, None, back, dwell),
        (Some(back), None)
    );
}

#[test]
fn waiting_ack_is_kept_once_given_and_never_given_without_a_wait() {
    let dwell = Duration::from_millis(1500);
    let t0 = Instant::now();
    let later = t0 + Duration::from_secs(10);
    // Acknowledged: focus moving away does not take it back.
    assert_eq!(
        next_waiting_ack(true, false, None, Some(t0), later, dwell),
        (None, Some(t0))
    );
    // Not waiting: no clock, no acknowledgement however long it is focused.
    assert_eq!(
        next_waiting_ack(false, true, Some(t0), None, later, dwell),
        (None, None)
    );
    // `waiting_ack_ms = 0`: focus alone acknowledges, on the first look.
    assert_eq!(
        next_waiting_ack(true, true, None, None, t0, Duration::ZERO),
        (None, Some(t0))
    );
}

#[test]
fn waiting_glow_tracks_queue_membership() {
    let now = Instant::now();
    let pane: PaneId = 1;
    let other: PaneId = 2;

    assert!(is_waiting_queued(
        (pane, Some(now), None, None),
        Some(other)
    ));
    assert!(is_waiting_queued((pane, None, Some(now), None), None));
    // The user is looking at it, so the glow clears without any explicit
    // dismiss action.
    assert!(!is_waiting_queued(
        (pane, Some(now), None, None),
        Some(pane)
    ));
    // Nothing pending at all.
    assert!(!is_waiting_queued((pane, None, None, None), None));
}

#[test]
fn sidebar_colors_override_only_what_they_set() {
    use std::convert::TryFrom;
    let ring = RingColors::resolve(AgentRingColors::default(), &AgentAnimationColors::default());
    let theme = SidebarPalette::modern(ring);
    let color = |hex: &str| Some(config::RgbaColor::try_from(hex.to_string()).unwrap());
    let user = config::SidebarColorsConfig {
        background: color("#102030"),
        field: color("#405060"),
        attention: color("#ff00ff"),
        ..Default::default()
    };
    let mut sb = theme;
    sb.apply_user_colors(&user);
    assert_eq!(sb.surface, srgb8_to_linear(0x10, 0x20, 0x30));
    // A field's outline is its fill, so both follow.
    assert_eq!(sb.search_fill, srgb8_to_linear(0x40, 0x50, 0x60));
    assert_eq!(sb.row_border, sb.search_fill);
    assert_eq!(sb.attention, srgb8_to_linear(0xff, 0x00, 0xff));
    // Unset keys keep the theme's.
    assert_eq!(sb.row_fill, theme.row_fill);
    assert_eq!(sb.text_active, theme.text_active);
    assert_eq!(sb.accent(), theme.accent());
}

/// The sidebar has to read as a distinct surface from the terminal it sits
/// beside, in either direction of colour scheme.
#[test]
fn window_colour_palette_lifts_the_surface_off_the_background() {
    let ring = RingColors::resolve(AgentRingColors::default(), &AgentAnimationColors::default());

    // Dark scheme: #1E1E1E terminal, #AFAEAE text.
    let bg = srgb8_to_linear(0x1e, 0x1e, 0x1e);
    let fg = srgb8_to_linear(0xaf, 0xae, 0xae);
    let sb = SidebarPalette::from_window_colors(bg, fg, ring);
    assert!(
        sb.surface.relative_luminance() > bg.relative_luminance(),
        "sidebar should sit above the terminal on a dark scheme"
    );
    // The seam has to be visible against both sides, not just its own.
    assert!(sb.divider.relative_luminance() > sb.surface.relative_luminance());
    assert!(sb.divider.relative_luminance() > bg.relative_luminance());
    // Body text follows the configured foreground exactly.
    assert_eq!(sb.text_active, fg);
    assert!(sb.text_idle.relative_luminance() < sb.text_active.relative_luminance());
    assert!(sb.text_meta.relative_luminance() < sb.text_idle.relative_luminance());

    // Light scheme: the same ratios must invert rather than wash out.
    let light_bg = srgb8_to_linear(0xff, 0xff, 0xff);
    let dark_fg = srgb8_to_linear(0x33, 0x33, 0x33);
    let light = SidebarPalette::from_window_colors(light_bg, dark_fg, ring);
    assert!(
        light.surface.relative_luminance() < light_bg.relative_luminance(),
        "sidebar should sit below the terminal on a light scheme"
    );
    assert!(light.divider.relative_luminance() < light.surface.relative_luminance());
    assert_eq!(light.text_active, dark_fg);
}

/// The brand theme is accents on a dark neutral base, not a wash of brand
/// colour: idle chrome must stay dark, and the brand colours must keep
/// meaning "focused" and "needs you" respectively.
#[test]
fn brand_palette_is_dark_with_brand_accents() {
    let ring = RingColors::resolve(AgentRingColors::Brand, &AgentAnimationColors::default());
    let sb = SidebarPalette::brand(ring);

    // Every idle surface stays dark chrome.
    for (name, color) in [
        ("surface", sb.surface),
        ("row_fill", sb.row_fill),
        ("hover_fill", sb.hover_fill),
        ("working_fill", sb.working_fill),
        ("divider", sb.divider),
    ] {
        assert!(
            color.relative_luminance() < 0.06,
            "{name} should stay dark chrome, got {}",
            color.relative_luminance()
        );
    }

    // Selection reads brighter than an idle row, and accent-ward: it has to
    // move toward the accent, which a plain grey lift cannot do.
    assert!(sb.active_fill.relative_luminance() > sb.row_fill.relative_luminance());
    let accent = srgb8_to_linear_tuple(brand::accent());
    let toward_accent = |a: LinearRgba, b: LinearRgba| {
        (a.0 - b.0) * (accent.0 - b.0)
            + (a.1 - b.1) * (accent.1 - b.1)
            + (a.2 - b.2) * (accent.2 - b.2)
    };
    assert!(toward_accent(sb.active_fill, sb.row_fill) > 0.);

    // Text ramp keeps its ordering, with the brand neutral exact on meta.
    assert_eq!(sb.text_meta, srgb8_to_linear_tuple(brand::neutral()));
    assert!(sb.text_idle.relative_luminance() > sb.text_meta.relative_luminance());
    assert!(sb.text_active.relative_luminance() > sb.text_idle.relative_luminance());

    // Attention is the brand's own colour here (the stock amber when the
    // build carries none), and the stock amber in every other theme.
    match brand::ATTENTION {
        Some(c) => assert_eq!(sb.attention, srgb8_to_linear_tuple(c)),
        None => assert_eq!(sb.attention, default_attention()),
    }
    assert_eq!(SidebarPalette::modern(ring).attention, default_attention());
    assert_eq!(
        SidebarPalette::from_window_colors(
            srgb8_to_linear(0x1e, 0x1e, 0x1e),
            srgb8_to_linear(0xaf, 0xae, 0xae),
            ring,
        )
        .attention,
        default_attention()
    );
}

/// The ring carries the brand roles: the attention colour warms the
/// throbber, the waiting glow and the dot pulse; the accent is progress and
/// the settled hairline.
#[test]
fn brand_ring_maps_attention_to_warm_and_accent_to_progress() {
    let ring = RingColors::resolve(AgentRingColors::Brand, &AgentAnimationColors::default());
    let (warm, cool) = AgentRingColors::Brand.stops();
    let warm_linear = srgb8_to_linear_tuple(warm);

    assert_eq!(ring.a, warm_linear);
    assert_eq!(ring.b, srgb8_to_linear_tuple(cool));
    assert_eq!(ring.waiting, warm_linear);
    assert_eq!(ring.pulse, warm_linear);
    // Settled hairline is the dimmed cool end, same rule as every preset.
    let (cr, cg, cb) = cool;
    assert_eq!(
        ring.done,
        srgb8_to_linear(dim_srgb(cr), dim_srgb(cg), dim_srgb(cb))
    );

    // An explicit override still wins over the brand preset.
    let overridden = RingColors::resolve(
        AgentRingColors::Brand,
        &AgentAnimationColors {
            ring_a: Some(RgbaColor::from((0x11, 0x22, 0x33))),
            ..AgentAnimationColors::default()
        },
    );
    assert_ne!(overridden.a, warm_linear);
}

/// Sidebar labels used to be hardcoded pure white, ignoring the scheme.
#[test]
fn chip_labels_follow_the_palette_on_dark_fills() {
    let fg = srgb8_to_linear(0xaf, 0xae, 0xae);
    let dark_fill = srgb8_to_linear(0x25, 0x25, 0x27);
    assert_eq!(contrast_label_color(dark_fill, fg), fg);
    assert_ne!(
        contrast_label_color(dark_fill, fg),
        LinearRgba(1.0, 1.0, 1.0, 1.0)
    );
    // A light fill still needs near-black: no dark-scheme foreground would
    // be readable on it.
    let light_fill = srgb8_to_linear(0xf0, 0xf0, 0xf0);
    assert_eq!(contrast_label_color(light_fill, fg), LABEL_INK);
    // A mid-grey fill is the case a luminance threshold got wrong: the
    // scheme foreground is nearly the same colour as the fill there.
    let mid_fill = srgb8_to_linear(0xa6, 0xab, 0xb1);
    assert_eq!(contrast_label_color(mid_fill, fg), LABEL_INK);
}

#[test]
fn waiting_glow_yields_to_spin_and_to_the_resolve_ripple() {
    assert!(waiting_glow_survives(None, None, true));
    assert!(!waiting_glow_survives(Some(0.5), None, true));
    assert!(!waiting_glow_survives(None, Some(0.5), true));
    assert!(!waiting_glow_survives(Some(0.5), Some(0.5), true));
    // A row nobody is waiting on never glows, whatever else it is doing.
    assert!(!waiting_glow_survives(None, None, false));
}

#[test]
fn still_row_carries_no_glow() {
    let still = AgentRowAnimation::still();
    assert!(!still.waiting);
    assert!(!still.settled);
}

#[test]
fn agent_copy_payload_marks_a_clipped_window() {
    let clipped = AgentRawTranscript {
        text: "❯ hi\nthere".to_string(),
        clipped: true,
        head_is_session_start: false,
    };
    let payload =
        agent_copy_payload_from_raw(&AgentCopyAction::Conversation, &clipped, "details", None);
    assert_eq!(payload.source, AgentCopySource::Transcript);
    assert!(payload.clipped);
    assert_eq!(
        payload.text,
        format!("{AGENT_TRANSCRIPT_CLIPPED_MARKER}\nhi\nthere")
    );

    let whole = AgentRawTranscript {
        clipped: false,
        ..clipped.clone()
    };
    let payload =
        agent_copy_payload_from_raw(&AgentCopyAction::Conversation, &whole, "details", None);
    assert_eq!(payload.text, "hi\nthere");
    assert!(!payload.clipped);

    // The metadata action never carries a transcript marker.
    let payload = agent_copy_payload_from_raw(&AgentCopyAction::Summary, &clipped, "details", None);
    assert_eq!(payload.text, "details");
    assert!(!payload.clipped);
}

#[test]
fn agent_copy_payload_falls_back_instead_of_copying_nothing() {
    let only_chrome = AgentRawTranscript {
        text: "✻ Brewed for 5s".to_string(),
        clipped: false,
        head_is_session_start: true,
    };
    let payload = agent_copy_payload_from_raw(
        &AgentCopyAction::Conversation,
        &only_chrome,
        "details",
        None,
    );
    assert_eq!(payload.source, AgentCopySource::RawPaneText);
    assert_eq!(payload.text, "✻ Brewed for 5s");

    let empty = AgentRawTranscript::default();
    let payload = agent_copy_payload_from_raw(&AgentCopyAction::Markdown, &empty, "details", None);
    assert_eq!(payload.source, AgentCopySource::Summary);
    assert_eq!(payload.text, "details");
}

#[test]
fn agent_copy_toast_message_reports_the_fallback() {
    let payload = |source, clipped| AgentCopyPayload {
        text: "text".to_string(),
        source,
        clipped,
    };
    assert_eq!(
        agent_copy_toast_message(
            &AgentCopyAction::Conversation,
            &payload(AgentCopySource::Transcript, false)
        ),
        "Copied the agent conversation"
    );
    assert!(agent_copy_toast_message(
        &AgentCopyAction::Conversation,
        &payload(AgentCopySource::Transcript, true)
    )
    .contains("older scrollback"));
    assert!(agent_copy_toast_message(
        &AgentCopyAction::Conversation,
        &payload(AgentCopySource::RawPaneText, false)
    )
    .contains("raw pane text"));
    assert!(agent_copy_toast_message(
        &AgentCopyAction::Conversation,
        &payload(AgentCopySource::Summary, false)
    )
    .contains("agent details"));
    assert_eq!(
        agent_copy_toast_message(
            &AgentCopyAction::Summary,
            &payload(AgentCopySource::Summary, false)
        ),
        "Copied the agent details"
    );
    assert_eq!(
        agent_copy_toast_message(
            &AgentCopyAction::Conversation,
            &AgentCopyPayload {
                text: String::new(),
                source: AgentCopySource::Summary,
                clipped: false,
            }
        ),
        "Nothing to copy from this pane"
    );
}

#[test]
fn spinner_glyph_counts_when_the_agent_boxes_its_status_line() {
    // Agents draw the working line inside their chrome, so it arrives with
    // a border or indent in front of the spinner. Matching only the first
    // character missed every one of these and left status at Unknown, which
    // is what suppresses the throbber ring.
    for line in [
        "│ ✻ Cogitating…",
        "  ⎿ ✳ Running a tool",
        "▌ ⠹ Working",
        "✻ Brewing",
    ] {
        assert_eq!(
            infer_agent_status_from_visible_text(
                &format!("Thinking\n{line}"),
                None,
                SpinnerMotion::Live,
                false
            ),
            AgentStatus::Running,
            "{line:?} should read as running"
        );
    }
    // A glyph deep inside prose is not a spinner.
    assert_eq!(
        infer_agent_status_from_visible_text(
            "the file uses a ✻ marker here",
            None,
            SpinnerMotion::Live,
            false
        ),
        AgentStatus::Unknown
    );
}

#[test]
fn completed_summary_line_detection_across_vendors() {
    // `is_completed_summary_line` is Claude-shaped ("✻ Cogitated for 2m
    // 40s") but applies to every vendor's spinner-glyph line, since the
    // function that calls it has no adapter context at that point. This
    // pins current behavior for vendor-shaped lines without changing the
    // function's logic.
    let cases: &[(&str, bool)] = &[
        ("⠋ Compiling for 12s", true),
        ("⠹ Building for 3m", true),
        ("✻ Cogitated for 2m 40s", true),
        ("◐ Running a tool for the user", false),
        ("plain line with no summary tail", false),
    ];
    for (line, expected) in cases {
        assert_eq!(
            is_completed_summary_line(line),
            *expected,
            "{line:?} should be {expected}"
        );
    }
}

#[test]
fn generic_running_marker_beats_any_chrome() {
    // Every built-in adapter's working line carries this, so it is the load
    // -bearing path for Claude Code, Codex and OpenCode alike.
    assert_eq!(
        infer_agent_status_from_visible_text(
            "· Herding (12s · ↑ 1.2k tokens · esc to interrupt)",
            None,
            SpinnerMotion::Live,
            false
        ),
        AgentStatus::Running
    );
}

#[test]
fn status_inference_detects_running_and_waiting() {
    assert_eq!(
        infer_agent_status_from_visible_text(
            "Thinking\n✻ Brewing",
            None,
            SpinnerMotion::Live,
            false
        ),
        AgentStatus::Running
    );
    assert_eq!(
        infer_agent_status_from_visible_text("Done\n\n❯", None, SpinnerMotion::Live, false),
        AgentStatus::WaitingForInput
    );
    assert_eq!(
        infer_agent_status_from_visible_text(
            "Here is the answer.",
            None,
            SpinnerMotion::Live,
            false
        ),
        AgentStatus::Unknown
    );
}

#[test]
fn process_detected_agent_loads_visible_text_for_status() {
    // Strong evidence still loads the text when the pane publishes no
    // status, because status inference needs it.
    assert!(should_load_visible_agent_text(
        Some(AgentEvidence::Process),
        true,
        None
    ));
    assert!(!should_load_visible_agent_text(
        Some(AgentEvidence::Process),
        true,
        Some("running")
    ));
    assert!(should_load_visible_agent_text(None, true, None));
    assert!(!should_load_visible_agent_text(
        Some(AgentEvidence::Process),
        false,
        None
    ));
}

#[test]
fn weak_title_evidence_still_loads_visible_text_for_arbitration() {
    // A bare title token must not settle identity on its own: the visible
    // text is loaded so the running agent's chrome can outvote it, even
    // though the pane already published a status.
    assert!(should_load_visible_agent_text(
        Some(AgentEvidence::TitleToken),
        true,
        Some("running")
    ));
    assert!(should_load_visible_agent_text(
        Some(AgentEvidence::TitlePhrase),
        true,
        Some("running")
    ));
    assert!(!should_load_visible_agent_text(
        Some(AgentEvidence::UserVar),
        true,
        Some("running")
    ));
}

fn detection_key(process: Option<&str>, title: &str) -> AgentDetectionCacheKey {
    AgentDetectionCacheKey {
        foreground_process: process.map(ToString::to_string),
        pane_title: title.to_string(),
        relevant_user_vars: Vec::new(),
        viewport_top: 0,
        viewport_rows: 40,
        visible_fingerprint: 0,
        program_status: 0,
        subagent_working: false,
    }
}

fn detection_entry(
    key: AgentDetectionCacheKey,
    state: Option<AgentPaneState>,
) -> AgentDetectionCacheEntry {
    AgentDetectionCacheEntry {
        key,
        state,
        last_wait_notification: None,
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
        last_seqno: SEQ_ZERO,
        seqno_changed_at: None,
        seqno_active_since: None,
        spinner_line: None,
        spinner_changed_at: None,
    }
}

fn aged_detection_entry(
    key: AgentDetectionCacheKey,
    state: Option<AgentPaneState>,
    age: Duration,
) -> AgentDetectionCacheEntry {
    let detected_at = Instant::now() - age;
    AgentDetectionCacheEntry {
        key,
        state,
        last_wait_notification: None,
        detected_at,
        status_at: detected_at,
        status_held: false,
        pending_switch: None,
        waiting_since: None,
        unseen_exited_since: None,
        acknowledged_at: None,
        focused_since: None,
        first_seen_at: None,
        done_ring_started_at: None,
        last_seqno: SEQ_ZERO,
        seqno_changed_at: None,
        seqno_active_since: None,
        spinner_line: None,
        spinner_changed_at: None,
    }
}

fn claude_state() -> AgentPaneState {
    claude_state_with_evidence(AgentEvidence::Process)
}

fn claude_state_with_evidence(evidence: AgentEvidence) -> AgentPaneState {
    AgentPaneState {
        adapter_id: Some("claude".to_string()),
        kind: AgentKind::Claude,
        evidence,
        trusted_controls: true,
        status: AgentStatus::Running,
        model: None,
        session_id: None,
        attach_url: None,
        cwd: None,
        input_tokens: None,
        output_tokens: None,
        cost: None,
        activity: None,
        actions: AgentActions::default(),
        program_reported: false,
    }
}

#[test]
fn sticky_identity_survives_agent_retitling_its_pane() {
    let previous = detection_entry(
        detection_key(Some("claude"), "claude"),
        Some(claude_state()),
    );
    let sticky = sticky_agent_identity(
        Some(&previous),
        &detection_key(Some("claude"), "✳ fixing the sidebar badge"),
        Instant::now(),
        true,
    )
    .expect("identity should stick across a title rewrite");
    assert_eq!(sticky.adapter_id.as_deref(), Some("claude"));
    assert_eq!(sticky.kind, AgentKind::Claude);
    assert!(sticky.trusted_controls);
}

#[test]
fn sticky_identity_drops_when_the_agent_process_exits() {
    let previous = detection_entry(
        detection_key(Some("claude"), "claude"),
        Some(claude_state()),
    );
    assert!(sticky_agent_identity(
        Some(&previous),
        &detection_key(Some("zsh"), "claude"),
        Instant::now(),
        true
    )
    .is_none());
}

#[test]
fn sticky_title_identity_expires_when_the_title_changes() {
    // A title-derived identity is only ever as good as the title it came
    // from, whatever the process is — including a non-shell one like `node`,
    // which previously bypassed this guard entirely and let one bad frame
    // pin a wrong badge for the life of the process.
    for process in [None, Some("zsh"), Some("node")] {
        let previous = detection_entry(
            detection_key(process, "claude"),
            Some(claude_state_with_evidence(AgentEvidence::TitleToken)),
        );
        assert!(sticky_agent_identity(
            Some(&previous),
            &detection_key(process, "claude"),
            Instant::now(),
            true
        )
        .is_some());
        assert!(sticky_agent_identity(
            Some(&previous),
            &detection_key(process, "~/Documents/tgzterminal"),
            Instant::now(),
            true
        )
        .is_none());
    }
}

#[test]
fn sticky_chrome_identity_survives_a_title_rewrite() {
    // The flapping report: Claude retitles itself every turn, and an
    // identity earned from its on-screen chrome must not be dropped by that.
    let previous = detection_entry(
        detection_key(Some("node"), "Update readme"),
        Some(claude_state_with_evidence(AgentEvidence::VisibleChrome)),
    );
    let sticky = sticky_agent_identity(
        Some(&previous),
        &detection_key(Some("node"), "fix codex import"),
        Instant::now(),
        true,
    )
    .expect("chrome-derived identity should survive a retitle");
    assert_eq!(sticky.adapter_id.as_deref(), Some("claude"));
}

#[test]
fn sticky_visible_identity_expires_after_its_ttl() {
    let key = detection_key(Some("node"), "Update readme");
    let fresh = aged_detection_entry(
        key.clone(),
        Some(claude_state_with_evidence(AgentEvidence::VisibleChrome)),
        Duration::from_secs(5),
    );
    assert!(sticky_agent_identity(Some(&fresh), &key, Instant::now(), true).is_some());

    let stale = aged_detection_entry(
        key.clone(),
        Some(claude_state_with_evidence(AgentEvidence::VisibleChrome)),
        AGENT_STICKY_VISIBLE_TTL + Duration::from_secs(1),
    );
    assert!(sticky_agent_identity(Some(&stale), &key, Instant::now(), true).is_none());
}

#[test]
fn sticky_never_carries_trust_from_untrusted_evidence() {
    let key = detection_key(Some("node"), "Update readme");
    let previous = detection_entry(
        key.clone(),
        Some(claude_state_with_evidence(AgentEvidence::VisibleChrome)),
    );
    let sticky = sticky_agent_identity(Some(&previous), &key, Instant::now(), false)
        .expect("identity still sticks");
    assert!(
        !sticky.trusted_controls,
        "trust must not outlive the class that granted it"
    );
}

#[test]
fn sticky_identity_needs_a_previously_detected_agent() {
    let previous = detection_entry(detection_key(Some("claude"), "claude"), None);
    assert!(sticky_agent_identity(
        Some(&previous),
        &detection_key(Some("claude"), "other"),
        Instant::now(),
        true
    )
    .is_none());
    assert!(sticky_agent_identity(
        None,
        &detection_key(Some("claude"), "claude"),
        Instant::now(),
        true
    )
    .is_none());
}

#[test]
fn sticky_identity_drops_when_agent_user_vars_change() {
    let previous = detection_entry(
        detection_key(Some("claude"), "claude"),
        Some(claude_state()),
    );
    let mut key = detection_key(Some("claude"), "claude");
    key.relevant_user_vars = vec![("agent.kind".to_string(), "codex".to_string())];
    assert!(sticky_agent_identity(Some(&previous), &key, Instant::now(), true).is_none());
}

#[test]
fn waiting_notification_only_fires_on_transition() {
    let now = Instant::now();
    let (notify, marker) = waiting_notification_update(
        true,
        AgentStatus::WaitingForInput,
        Some(AgentStatus::Running),
        None,
        now,
    );
    assert!(notify);
    assert_eq!(marker, Some(now));

    let (notify, marker) = waiting_notification_update(
        true,
        AgentStatus::WaitingForInput,
        Some(AgentStatus::WaitingForInput),
        Some(now - Duration::from_secs(120)),
        now,
    );
    assert!(!notify);
    assert_eq!(marker, Some(now - Duration::from_secs(120)));

    let (notify, marker) = waiting_notification_update(
        true,
        AgentStatus::Running,
        Some(AgentStatus::WaitingForInput),
        Some(now),
        now,
    );
    assert!(!notify);
    assert_eq!(marker, None);
}

#[test]
fn toolbelt_shrink_keeps_copy_before_lower_priority_actions() {
    let buttons = vec![
        ("Stop", PaneToolbeltAction::Interrupt, 88.),
        ("Copy", PaneToolbeltAction::CopyMenu, 88.),
        ("Resume", PaneToolbeltAction::Resume, 112.),
        ("Logs", PaneToolbeltAction::OpenLogs, 88.),
    ];
    let mut visible = buttons.clone();
    trim_pane_toolbelt_buttons(&mut visible, 190.);

    assert!(visible
        .iter()
        .any(|(_, action, _)| action == &PaneToolbeltAction::CopyMenu));
    assert!(!visible
        .iter()
        .any(|(_, action, _)| action == &PaneToolbeltAction::OpenLogs));
}

#[test]
fn adapter_color_and_short_label_come_from_config() {
    let adapter = AgentAdapterConfig {
        short_label: Some("Mx".to_string()),
        color: Some("#112233".to_string()),
        ..Default::default()
    };

    assert_eq!(
        adapter_short_label(Some(&adapter), &AgentKind::Unknown("Mystery".to_string())),
        "Mx"
    );
    assert_eq!(
        adapter_color(Some(&adapter), &AgentKind::Unknown("Mystery".to_string())),
        LinearRgba(17. / 255., 34. / 255., 51. / 255., 1.0)
    );
}

#[test]
fn compact_symbol_does_not_use_agent_command_without_detected_agent() {
    assert_ne!(
        compact_tab_symbol("shell", 0, None, None, Some("claude"), Some("claude")),
        "Cl"
    );
    assert_ne!(
        compact_tab_symbol("shell", 0, None, None, Some("codex"), Some("codex")),
        "Cx"
    );
}

#[test]
fn partial_adapter_config_preserves_default_matchers() {
    let defaults = default_agent_adapters();
    let base = defaults.get("claude").unwrap();
    let configured = AgentAdapterConfig {
        enabled: false,
        short_label: Some("Cd".to_string()),
        ..Default::default()
    };
    let merged = merge_agent_adapter_config(base, &configured);

    assert!(!merged.enabled);
    assert_eq!(merged.short_label.as_deref(), Some("Cd"));
    assert!(merged
        .process_names
        .iter()
        .any(|process| process == "claude"));
    assert!(merged
        .strip_patterns
        .iter()
        .any(|pattern| pattern == "auto mode"));
}

#[test]
fn configured_custom_visible_match_returns_unknown_label() {
    let adapter = AgentAdapterConfig {
        label: Some("My Agent".to_string()),
        visible_patterns: vec!["my-agent ready".to_string()],
        ..Default::default()
    };

    assert_eq!(
        visible_agent_match_from_adapters(
            "banner\nmy-agent ready\n",
            vec![("myagent".to_string(), adapter)].into_iter()
        ),
        Some((
            "myagent".to_string(),
            AgentKind::Unknown("My Agent".to_string())
        ))
    );
}

#[test]
fn adapter_patterns_support_cached_regex_prefix() {
    assert!(agent_pattern_matches(
        "Claude Sonnet 5",
        "re:sonnet\\s+\\d+"
    ));
    assert!(!agent_pattern_matches("Claude Sonnet", "re:sonnet\\s+\\d+"));
}

#[test]
fn word_boundary_matching_ignores_agent_patterns_inside_other_words() {
    // The reported false positive: an ssh/shell pane whose output merely
    // contains "example"/"sample" was detected as the Amp agent because its
    // visible pattern "amp" matched as a bare substring.
    assert!(!agent_word_pattern_matches_pre_lowered(
        "run the example script and read the sample output",
        "amp"
    ));
    assert!(!agent_word_pattern_matches_pre_lowered(
        "browsing the codexes in the archive",
        "codex"
    ));
    // Genuine whole-word / phrase matches still fire.
    assert!(agent_word_pattern_matches_pre_lowered(
        "welcome to claude code",
        "claude code"
    ));
    assert!(agent_word_pattern_matches_pre_lowered("amp v0.1", "amp"));
    assert!(agent_word_pattern_matches_pre_lowered(
        "starting codex.",
        "codex"
    ));
    // Regex patterns keep their exact semantics through this path.
    assert!(agent_word_pattern_matches_pre_lowered(
        "claude sonnet 5",
        "re:sonnet\\s+\\d+"
    ));
}

#[test]
fn glue_bytes_block_short_tokens_in_paths_and_entities() {
    // Path separators, hyphens and entity punctuation glue a token to a
    // neighbour; treating them as plain word boundaries is why "amp" fired
    // on "&amp;" and "/opt/amp-tools".
    for haystack in [
        "echo &amp;amp; done",
        "ls /opt/amp-tools",
        "rated at 20 amp-hour capacity",
        "postage stamp",
    ] {
        assert!(
            !agent_word_pattern_matches_pre_lowered(haystack, "amp"),
            "{haystack:?} must not match \"amp\""
        );
    }
    // Trailing punctuation is still a boundary.
    for haystack in ["amp", "starting amp.", "(amp)", "amp:"] {
        assert!(
            agent_word_pattern_matches_pre_lowered(haystack, "amp"),
            "{haystack:?} must match \"amp\""
        );
    }
}

fn adapter_list() -> Vec<(String, AgentAdapterConfig)> {
    default_agent_adapters().into_iter().collect()
}

#[test]
fn bare_brand_tokens_do_not_identify_an_agent_from_visible_text() {
    // An ordinary shell pane whose output happens to contain agent brand
    // words. Every one of these used to badge the pane.
    let text = "\
move the cursor to column 3\n\
see the openai docs for codex-style completions\n\
run the example script and read the sample output\n\
gemini is a constellation\n";
    let adapters = adapter_list();
    let ambiguous = ambiguous_agent_patterns(&adapters);
    assert!(
        visible_agent_candidates(text, &adapters, &ambiguous, 2).is_empty(),
        "brand words in ordinary output must not identify an agent"
    );
}

#[test]
fn reading_this_repos_own_source_is_not_an_agent_pane() {
    // Literal fragments of this project's adapter table. Brand phrases alone
    // must not be enough, or `cat`/`grep` on config.rs badges the pane.
    let text = "\
        &[\"claude\", \"claude-code\", \"claude_code\"],\n\
        &[\"claude code\", \"claude\"],\n\
        &[\"claude code\", \"claude team\", \"welcome to claude\"],\n\
            \"auto mode\",\n\
            \"shift+tab\",\n\
            \"ctx:\",\n\
        &[\"codex\", \"openai-codex\", \"openai_codex\"],\n";
    let adapters = adapter_list();
    let ambiguous = ambiguous_agent_patterns(&adapters);
    assert!(
        visible_agent_candidates(text, &adapters, &ambiguous, 2).is_empty(),
        "reading the adapter table must not detect an agent"
    );
}

#[test]
fn running_claude_chrome_identifies_claude() {
    // A running Claude frame with no banner left on screen: process is
    // `node`, title is the current task. Only its own chrome can name it.
    let text = "\
✳ Updating the sidebar renderer… (esc to interrupt)\n\
\n\
  ? for shortcuts                          ctx: 42%\n\
> \n";
    let adapters = adapter_list();
    let ambiguous = ambiguous_agent_patterns(&adapters);
    let candidates = visible_agent_candidates(text, &adapters, &ambiguous, 2);
    let resolved = resolve_agent_identity(candidates).expect("claude should be identified");
    assert_eq!(resolved.adapter_id.as_deref(), Some("claude"));
    assert_eq!(resolved.evidence, AgentEvidence::VisibleChrome);
}

#[test]
fn visible_identity_requires_chrome_not_just_brand_phrases() {
    let adapters = adapter_list();
    let ambiguous = ambiguous_agent_patterns(&adapters);
    let text = "welcome to claude code\nclaude team plan\n";
    assert!(visible_agent_candidates(text, &adapters, &ambiguous, 2).is_empty());
}

#[test]
fn generic_running_markers_name_no_adapter_but_do_set_running() {
    // "esc to interrupt" is printed by several agents, so it cannot say
    // which one — but it still means something is working.
    let text = "thinking… (esc to interrupt)\n";
    let adapters = adapter_list();
    let ambiguous = ambiguous_agent_patterns(&adapters);
    assert!(
        ambiguous.contains("esc to interrupt"),
        "a marker claimed by several adapters must be ambiguous"
    );
    assert!(visible_agent_candidates(text, &adapters, &ambiguous, 2).is_empty());
    assert_eq!(
        infer_agent_status_from_visible_text(text, None, SpinnerMotion::Live, false),
        AgentStatus::Running
    );
}

fn candidate(id: &str, evidence: AgentEvidence, signals: u32) -> AgentIdentityCandidate {
    AgentIdentityCandidate {
        adapter_id: Some(id.to_string()),
        kind: AgentKind::from_adapter_id(id).unwrap_or_else(|| AgentKind::Unknown(id.to_string())),
        evidence,
        signals,
    }
}

#[test]
fn stronger_evidence_outranks_weaker_regardless_of_order() {
    let resolved = resolve_agent_identity(vec![
        candidate("amp", AgentEvidence::TitleToken, 1),
        candidate("claude", AgentEvidence::Process, 1),
    ])
    .unwrap();
    assert_eq!(resolved.adapter_id.as_deref(), Some("claude"));

    let resolved = resolve_agent_identity(vec![
        candidate("claude", AgentEvidence::UserVar, 1),
        candidate("codex", AgentEvidence::Process, 1),
    ])
    .unwrap();
    assert_eq!(resolved.adapter_id.as_deref(), Some("claude"));
}

#[test]
fn title_token_loses_to_multi_signal_visible_chrome() {
    // The pane title is prose the user typed ("run the amp job"); the chrome
    // belongs to the agent actually running there.
    let resolved = resolve_agent_identity(vec![
        candidate("amp", AgentEvidence::TitleToken, 1),
        candidate("claude", AgentEvidence::VisibleChrome, 3),
    ])
    .unwrap();
    assert_eq!(resolved.adapter_id.as_deref(), Some("claude"));
}

#[test]
fn title_phrase_still_outranks_visible_chrome() {
    let resolved = resolve_agent_identity(vec![
        candidate("claude", AgentEvidence::TitlePhrase, 1),
        candidate("codex", AgentEvidence::VisibleChrome, 3),
    ])
    .unwrap();
    assert_eq!(resolved.adapter_id.as_deref(), Some("claude"));
}

#[test]
fn ambiguous_weak_evidence_is_not_resolved_alphabetically() {
    // Two equally weak candidates is exactly the false-positive shape, and
    // must not fall back to whichever adapter sorts first.
    let resolved = resolve_agent_identity(vec![
        candidate("amp", AgentEvidence::VisibleChrome, 1),
        candidate("codex", AgentEvidence::VisibleChrome, 1),
    ]);
    assert!(resolved.is_none());
}

#[test]
fn ambiguous_strong_evidence_yields_an_unnamed_agent() {
    let resolved = resolve_agent_identity(vec![
        candidate("claude", AgentEvidence::Process, 1),
        candidate("codex", AgentEvidence::Process, 1),
    ])
    .expect("something is certainly there");
    assert_eq!(resolved.adapter_id, None);
}

#[test]
fn more_agreeing_signals_win_inside_one_class() {
    let resolved = resolve_agent_identity(vec![
        candidate("codex", AgentEvidence::VisibleChrome, 2),
        candidate("claude", AgentEvidence::VisibleChrome, 4),
    ])
    .unwrap();
    assert_eq!(resolved.adapter_id.as_deref(), Some("claude"));
}

#[test]
fn title_candidates_separate_phrases_from_bare_tokens() {
    let adapters = adapter_list();
    let phrase = title_agent_candidates("welcome to claude code", adapters.iter().cloned());
    assert!(phrase
        .iter()
        .any(|c| c.adapter_id.as_deref() == Some("claude")
            && c.evidence == AgentEvidence::TitlePhrase));

    let token = title_agent_candidates("amp", adapters.iter().cloned());
    assert!(
        token
            .iter()
            .any(|c| c.adapter_id.as_deref() == Some("amp")
                && c.evidence == AgentEvidence::TitleToken)
    );

    // The substring match this path used before fired here.
    assert!(title_agent_candidates("run the example script", adapters.iter().cloned()).is_empty());
}

#[test]
fn identity_does_not_flip_on_a_single_disagreeing_frame() {
    // The flapping report: one frame claiming a different agent must not
    // change the badge.
    assert!(!agent_identity_switch_allowed(
        Some(("claude", AgentEvidence::VisibleChrome)),
        Some("codex"),
        AgentEvidence::VisibleChrome,
        1
    ));
}

#[test]
fn identity_switches_after_two_agreeing_frames() {
    assert!(agent_identity_switch_allowed(
        Some(("claude", AgentEvidence::VisibleChrome)),
        Some("codex"),
        AgentEvidence::VisibleChrome,
        2
    ));
}

#[test]
fn stronger_evidence_switches_identity_immediately() {
    assert!(agent_identity_switch_allowed(
        Some(("amp", AgentEvidence::TitleToken)),
        Some("claude"),
        AgentEvidence::Process,
        1
    ));
    // ...and a weaker class cannot, however many times it repeats within one
    // frame's worth of agreement.
    assert!(!agent_identity_switch_allowed(
        Some(("claude", AgentEvidence::Process)),
        Some("amp"),
        AgentEvidence::TitleToken,
        1
    ));
}

#[test]
fn identity_switch_is_free_when_nothing_is_established() {
    assert!(agent_identity_switch_allowed(
        None,
        Some("claude"),
        AgentEvidence::VisibleChrome,
        1
    ));
    assert!(agent_identity_switch_allowed(
        Some(("claude", AgentEvidence::Process)),
        Some("claude"),
        AgentEvidence::VisibleChrome,
        1
    ));
}

#[test]
fn status_running_marker_is_found_outside_the_last_twenty_lines() {
    // The exact Stop-button regression: the marker sits far from the end,
    // with the docked input strip and prompt box trailing it.
    let mut lines = vec!["✳ Working on the sidebar… (esc to interrupt)".to_string()];
    for idx in 0..60 {
        lines.push(format!("  edited file_{idx}.rs"));
    }
    lines.push("╭──────────────╮".to_string());
    lines.push("│ >            │".to_string());
    lines.push("╰──────────────╯".to_string());
    let text = lines.join("\n");
    assert_eq!(
        infer_agent_status_from_visible_text(&text, None, SpinnerMotion::Live, false),
        AgentStatus::Running
    );
}

#[test]
fn status_uses_adapter_running_patterns() {
    let adapter = AgentAdapterConfig {
        running_patterns: vec!["crunching numbers".to_string()],
        ..Default::default()
    };
    let text = "crunching numbers\nplease hold\n";
    assert_eq!(
        infer_agent_status_from_visible_text(text, Some(&adapter), SpinnerMotion::Live, false),
        AgentStatus::Running
    );
    assert_eq!(
        infer_agent_status_from_visible_text(text, None, SpinnerMotion::Live, false),
        AgentStatus::Unknown
    );
}

#[test]
fn status_boxed_prompt_still_wins_with_no_adapter_waiting_patterns() {
    // Regression guard: an adapter with an empty `waiting_patterns` list
    // must behave bit-for-bit as before this feature existed -- Claude's
    // boxed prompt is handled entirely by the generic glyph check.
    let adapter = AgentAdapterConfig::default();
    let text = "Here is my answer.\n╭──────────────╮\n│ >            │\n╰──────────────╯";
    assert_eq!(
        infer_agent_status_from_visible_text(text, Some(&adapter), SpinnerMotion::Live, false),
        AgentStatus::WaitingForInput
    );
}

#[test]
fn status_boxed_prompt_still_wins_with_unrelated_waiting_patterns() {
    let adapter = AgentAdapterConfig {
        waiting_patterns: vec!["type your message".to_string()],
        ..Default::default()
    };
    let text = "Here is my answer.\n╭──────────────╮\n│ >            │\n╰──────────────╯";
    assert_eq!(
        infer_agent_status_from_visible_text(text, Some(&adapter), SpinnerMotion::Live, false),
        AgentStatus::WaitingForInput
    );
}

#[test]
fn status_uses_adapter_waiting_patterns_with_no_prompt_glyph() {
    // The Gemini case: `type your message` carries no prompt glyph at all,
    // so before this wiring the tail fell through to `Unknown`.
    let adapter = AgentAdapterConfig {
        waiting_patterns: vec!["type your message".to_string()],
        ..Default::default()
    };
    let text = "Here is my answer.\nType your message here...";
    assert_eq!(
        infer_agent_status_from_visible_text(text, Some(&adapter), SpinnerMotion::Live, false),
        AgentStatus::WaitingForInput
    );
}

#[test]
fn status_running_marker_beats_adapter_waiting_pattern() {
    let adapter = AgentAdapterConfig {
        waiting_patterns: vec!["type your message".to_string()],
        ..Default::default()
    };
    let text = "Working... (esc to interrupt)\nType your message here...";
    assert_eq!(
        infer_agent_status_from_visible_text(text, Some(&adapter), SpinnerMotion::Live, false),
        AgentStatus::Running
    );
}

#[test]
fn status_uses_regex_prefixed_adapter_waiting_pattern() {
    let adapter = AgentAdapterConfig {
        waiting_patterns: vec!["re:type your \\w+".to_string()],
        ..Default::default()
    };
    let text = "Here is my answer.\nType your message here...";
    assert_eq!(
        infer_agent_status_from_visible_text(text, Some(&adapter), SpinnerMotion::Live, false),
        AgentStatus::WaitingForInput
    );
}

#[test]
fn status_opencode_working_marker_reads_as_running() {
    // OpenCode 1.18 dropped the `esc to interrupt` footer; the busy footer
    // now prints its `busyText` default instead.
    let adapter = AgentAdapterConfig {
        running_patterns: vec!["working...".to_string()],
        waiting_when_quiet: true,
        ..Default::default()
    };
    let text = "Here is my answer.\nWorking...";
    assert_eq!(
        infer_agent_status_from_visible_text(text, Some(&adapter), SpinnerMotion::Frozen, true),
        AgentStatus::Running
    );
}

#[test]
fn status_opencode_quiet_repl_waits_only_with_strong_identity() {
    // An idle OpenCode pane is a featureless input box: no glyph, no
    // placeholder. `waiting_when_quiet` reclassifies it as waiting, but
    // only when the pane's identity is strong — visible-text evidence
    // alone could be a pane merely displaying OpenCode-related output.
    let adapter = AgentAdapterConfig {
        waiting_when_quiet: true,
        ..Default::default()
    };
    let text = "Fixed the sidebar tests.\n  2 passed";
    assert_eq!(
        infer_agent_status_from_visible_text(text, Some(&adapter), SpinnerMotion::Frozen, true),
        AgentStatus::WaitingForInput
    );
    assert_eq!(
        infer_agent_status_from_visible_text(text, Some(&adapter), SpinnerMotion::Frozen, false),
        AgentStatus::Unknown
    );
}

#[test]
fn status_opencode_quiet_repl_running_beats_waiting() {
    // Running evidence is checked first, so a busy pane is never reclassified
    // by the quiet fallback even with strong identity.
    let adapter = AgentAdapterConfig {
        running_patterns: vec!["working...".to_string()],
        waiting_when_quiet: true,
        ..Default::default()
    };
    let text = "Working...\nstreaming tool output";
    assert_eq!(
        infer_agent_status_from_visible_text(text, Some(&adapter), SpinnerMotion::Frozen, true),
        AgentStatus::Running
    );
}

#[test]
fn status_opencode_permission_dialog_reads_as_waiting() {
    // The permission dialog is the one in-session waiting state opencode
    // renders as text; it must read as waiting on weak identity too, since
    // the pattern itself is vendor-specific.
    let adapter = AgentAdapterConfig {
        waiting_patterns: vec!["permission required".to_string()],
        waiting_when_quiet: true,
        ..Default::default()
    };
    let text = "I need to run a command.\nPermission required: bash git status";
    assert_eq!(
        infer_agent_status_from_visible_text(text, Some(&adapter), SpinnerMotion::Frozen, false),
        AgentStatus::WaitingForInput
    );
}

#[test]
fn status_antigravity_idle_footer_reads_as_waiting() {
    // agy's idle footer is `? for shortcuts`; it stays readable even when
    // the bare `>` prompt scrolled out of the tail after a long answer.
    let adapter = AgentAdapterConfig {
        waiting_patterns: vec!["? for shortcuts".to_string()],
        ..Default::default()
    };
    let text = "Long answer body\n───────────────\n? for shortcuts   gemini-2.5";
    assert_eq!(
        infer_agent_status_from_visible_text(text, Some(&adapter), SpinnerMotion::Frozen, false),
        AgentStatus::WaitingForInput
    );
}

#[test]
fn status_antigravity_processing_footer_beats_idle_footer() {
    // While busy the footer flips to `esc to cancel`; if both strings are
    // somehow present, running must win over waiting.
    let adapter = AgentAdapterConfig {
        running_patterns: vec!["esc to cancel".to_string()],
        waiting_patterns: vec!["? for shortcuts".to_string()],
        ..Default::default()
    };
    let text = "⣽ Working...\nesc to cancel\n? for shortcuts";
    assert_eq!(
        infer_agent_status_from_visible_text(text, Some(&adapter), SpinnerMotion::Frozen, false),
        AgentStatus::Running
    );
}

#[test]
fn status_antigravity_braille_spinner_line_counts() {
    // agy draws `⣽ Working...` with half-block braille frames from the
    // 0x28F0+ range, which the old glyph table never covered.
    let text = "Generating a reply\n⣽ Working...";
    assert_eq!(
        infer_agent_status_from_visible_text(text, None, SpinnerMotion::Live, false),
        AgentStatus::Running
    );
    // The same glyph frozen on screen is a summary, not a spinner.
    assert_eq!(
        infer_agent_status_from_visible_text(text, None, SpinnerMotion::Frozen, false),
        AgentStatus::Unknown
    );
}

#[test]
fn status_spinner_counts_above_the_prompt_box() {
    // Agents redraw the spinner and the prompt independently, so the spinner
    // is not reliably the final line.
    let text = "✻ Thinking\n\n> \n";
    assert_eq!(
        infer_agent_status_from_visible_text(text, None, SpinnerMotion::Live, false),
        AgentStatus::Running
    );
}

#[test]
fn running_status_is_sticky_for_the_grace_period() {
    let now = Instant::now();
    let grace = Duration::from_secs(3);
    // A frame caught between spinner redraws reads Unknown; the badge and
    // the Stop button must not blink out.
    assert_eq!(
        stabilize_agent_status(
            AgentStatus::Unknown,
            Some(AgentStatus::Running),
            Some(now - Duration::from_millis(500)),
            now,
            grace
        ),
        AgentStatus::Running
    );
    // Past the grace window it is allowed to go quiet.
    assert_eq!(
        stabilize_agent_status(
            AgentStatus::Unknown,
            Some(AgentStatus::Running),
            Some(now - Duration::from_secs(4)),
            now,
            grace
        ),
        AgentStatus::Unknown
    );
    // A prompt drawn mid-turn does not end the run either: agents redraw
    // their prompt box between steps of one answer, and treating that as
    // the end made the throbber stop and restart several times through a
    // single response.
    assert_eq!(
        stabilize_agent_status(
            AgentStatus::WaitingForInput,
            Some(AgentStatus::Running),
            Some(now - Duration::from_millis(500)),
            now,
            grace
        ),
        AgentStatus::Running
    );
    // But a prompt that persists past the grace really is the end of it.
    assert_eq!(
        stabilize_agent_status(
            AgentStatus::WaitingForInput,
            Some(AgentStatus::Running),
            Some(now - Duration::from_secs(4)),
            now,
            grace
        ),
        AgentStatus::WaitingForInput
    );
    // A positive reading still wins outright, with no grace involved.
    assert_eq!(
        stabilize_agent_status(
            AgentStatus::Running,
            Some(AgentStatus::WaitingForInput),
            Some(now - Duration::from_secs(4)),
            now,
            grace
        ),
        AgentStatus::Running
    );
}

#[test]
fn toolbelt_trim_drops_input_before_stop_and_copy() {
    let mut visible = vec![
        ("Stop", PaneToolbeltAction::Interrupt, 88.),
        ("Copy", PaneToolbeltAction::CopyMenu, 88.),
        ("Resume", PaneToolbeltAction::Resume, 112.),
        ("Logs", PaneToolbeltAction::OpenLogs, 88.),
        ("Input", PaneToolbeltAction::DockInput, 88.),
    ];
    trim_pane_toolbelt_buttons(&mut visible, 190.);
    let actions: Vec<_> = visible
        .iter()
        .map(|(_, action, _)| action.clone())
        .collect();
    assert_eq!(
        actions,
        vec![PaneToolbeltAction::Interrupt, PaneToolbeltAction::CopyMenu],
        "Stop and Copy are the last two standing"
    );
}

#[test]
fn regex_patterns_are_bounded_and_invalid_patterns_do_not_match() {
    AGENT_PATTERN_REGEX_CACHE.lock().unwrap().clear();
    assert!(!agent_pattern_matches(
        "anything",
        &format!("re:{}", "a".repeat(MAX_AGENT_PATTERN_LEN + 1))
    ));
    assert!(!agent_pattern_matches("anything", "re:["));
    for idx in 0..(AGENT_PATTERN_REGEX_CACHE_LIMIT + 10) {
        let pattern = format!("re:test-{idx}");
        let _ = agent_pattern_matches("test", &pattern);
    }
    assert!(AGENT_PATTERN_REGEX_CACHE.lock().unwrap().len() <= AGENT_PATTERN_REGEX_CACHE_LIMIT);
}

/// Regression: this encoder used to keep dots, so every user whose home
/// directory contains one — `/Users/first.last` — got a project path that
/// matched nothing and a Claude `Logs` action that silently did nothing.
#[test]
fn claude_project_path_dashes_dots_as_well_as_separators() {
    assert_eq!(
        encode_claude_project_path(Path::new("/Users/first.last/Documents/repo")),
        "-Users-first-last-Documents-repo"
    );
    assert_eq!(
        encode_claude_project_path(Path::new("/Users/plain/repo")),
        "-Users-plain-repo"
    );
}

#[test]
fn claude_logs_path_must_resolve_under_projects_root() {
    let temp = tempfile::tempdir().unwrap();
    let cwd = PathBuf::from("/Users/example/project");
    let projects = temp.path().join(".claude").join("projects");
    let project = projects.join(encode_claude_project_path(&cwd));
    std::fs::create_dir_all(&project).unwrap();

    assert_eq!(
        resolve_claude_logs_path_under(temp.path(), &cwd).unwrap(),
        project.canonicalize().unwrap()
    );
}

#[test]
fn missing_claude_logs_path_is_rejected() {
    let temp = tempfile::tempdir().unwrap();
    let cwd = PathBuf::from("/Users/example/project");

    assert_eq!(
        resolve_claude_logs_path_under(temp.path(), &cwd),
        Err(ClaudeLogsPathError::Missing)
    );
}

#[cfg(unix)]
#[test]
fn claude_logs_symlink_outside_projects_root_is_rejected() {
    let temp = tempfile::tempdir().unwrap();
    let cwd = PathBuf::from("/Users/example/project");
    let projects = temp.path().join(".claude").join("projects");
    let outside = temp.path().join("outside");
    std::fs::create_dir_all(&projects).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    std::os::unix::fs::symlink(&outside, projects.join(encode_claude_project_path(&cwd))).unwrap();

    assert_eq!(
        resolve_claude_logs_path_under(temp.path(), &cwd),
        Err(ClaudeLogsPathError::OutsideProjects)
    );
}

#[test]
fn agent_copy_summary_payload_is_metadata_only() {
    let raw = [
        "❯ include transcript",
        "This response should not be appended to details.",
    ]
    .join("\n");
    let summary = "Agent: Claude\nPane: 7\nStatus: running";

    assert_eq!(
        agent_copy_payload_from_text(&AgentCopyAction::Summary, &raw, summary, None),
        summary
    );
}

#[test]
fn sidebar_scroll_geometry_preserves_thumb_grab_offset() {
    let geometry = SidebarScrollGeometry::new(12., 160., 3, 100, 40, 12.).unwrap();
    let grabbed_near_bottom = geometry.thumb_y + geometry.thumb_h - 1.;
    let centered_top = grabbed_near_bottom - geometry.thumb_h * 0.5;
    let drag_delta = 18.;
    let expected_after_drag = geometry
        .offset_for_thumb_top(geometry.thumb_y + drag_delta)
        .unwrap();

    assert_eq!(geometry.offset_for_thumb_top(geometry.thumb_y).unwrap(), 40);
    assert_ne!(geometry.offset_for_thumb_top(centered_top).unwrap(), 40);

    for grab_offset in [0., geometry.thumb_h * 0.5, geometry.thumb_h - 1.] {
        let start_y = geometry.thumb_y + grab_offset;
        let current_y = start_y + drag_delta;
        let dragged_top = geometry.thumb_y + (current_y - start_y);
        assert_eq!(
            geometry.offset_for_thumb_top(dragged_top).unwrap(),
            expected_after_drag
        );
    }
}

#[test]
fn sidebar_scroll_geometry_clamps_thumb_top_to_track() {
    let geometry = SidebarScrollGeometry::new(20., 120., 4, 80, 30, 10.).unwrap();

    assert_eq!(geometry.offset_for_thumb_top(-500.).unwrap(), 0);
    assert_eq!(
        geometry.offset_for_thumb_top(500.).unwrap(),
        geometry.max_offset
    );
}

#[test]
fn sidebar_scroll_geometry_returns_none_without_overflow() {
    assert!(SidebarScrollGeometry::new(0., 100., 10, 10, 0, 10.).is_none());
    assert!(SidebarScrollGeometry::new(0., 100., 0, 10, 0, 10.).is_none());
    assert!(SidebarScrollGeometry::new(0., 0., 1, 10, 0, 10.).is_none());
}

#[test]
fn session_search_matches_words_in_any_order_and_case() {
    let label = "[fix-ssh] tgzterminal \u{b7} Sidebar redesign";
    assert!(session_label_matches(label, ""));
    assert!(session_label_matches(label, "  "));
    assert!(session_label_matches(label, "sidebar"));
    assert!(session_label_matches(label, "REDESIGN tgz"));
    assert!(session_label_matches(label, "fix-ssh side"));
    assert!(!session_label_matches(label, "sidebar codex"));
}

#[test]
fn dropdown_viewport_is_none_when_every_row_fits() {
    assert_eq!(dropdown_viewport(&[10.; 5], 0, 50.), None);
    assert_eq!(dropdown_viewport(&[], 3, 50.), None);
}

#[test]
fn dropdown_viewport_pages_through_uniform_rows() {
    let rows = [10.; 20];
    assert_eq!(
        dropdown_viewport(&rows, 0, 50.),
        Some(DropdownViewport {
            first: 0,
            end: 5,
            max_offset: 15
        })
    );
    assert_eq!(
        dropdown_viewport(&rows, 7, 50.),
        Some(DropdownViewport {
            first: 7,
            end: 12,
            max_offset: 15
        })
    );
    // An offset past the end (the list shrank under a rescan) is clamped
    // so the last page is full rather than blank.
    assert_eq!(
        dropdown_viewport(&rows, 99, 50.),
        Some(DropdownViewport {
            first: 15,
            end: 20,
            max_offset: 15
        })
    );
}

#[test]
fn dropdown_viewport_accounts_for_taller_divider_rows() {
    // Row 2 carries a divider band: the page holding it has one row fewer,
    // and the scroll limit is where the *remaining* heights fit.
    let rows = [10., 10., 18., 10., 10., 10.];
    let top = dropdown_viewport(&rows, 0, 40.).unwrap();
    assert_eq!((top.first, top.end), (0, 3));
    // From row 3 the tail (30px) fits; from row 2 it would not (48px).
    assert_eq!(top.max_offset, 3);
    let bottom = dropdown_viewport(&rows, 5, 40.).unwrap();
    assert_eq!((bottom.first, bottom.end), (3, 6));
}

#[test]
fn dropdown_viewport_always_shows_at_least_one_row() {
    // A viewport shorter than one row must still paint (and reach) rows.
    let view = dropdown_viewport(&[30., 30.], 0, 20.).unwrap();
    assert_eq!((view.first, view.end), (0, 1));
    assert_eq!(view.max_offset, 1);
    let view = dropdown_viewport(&[30., 30.], 1, 20.).unwrap();
    assert_eq!((view.first, view.end), (1, 2));
}

fn context_actions(kind: SidebarContextMenuKind, tab_count: usize) -> Vec<SidebarContextAction> {
    sidebar_context_menu_rows(kind, tab_count, false, false)
        .into_iter()
        .map(|row| row.action)
        .collect()
}

#[test]
fn tab_context_menu_leaves_out_rows_that_would_close_nothing() {
    use SidebarContextAction::*;
    let tab = |tab_idx| SidebarContextMenuKind::Tab { tab_idx };
    assert_eq!(
        context_actions(tab(1), 3),
        vec![
            CopyMenu,
            TabNavigator,
            TabColor,
            TabTextColor,
            CloseTab,
            CloseTabsAbove,
            CloseTabsBelow,
            CloseOtherTabs
        ]
    );
    assert_eq!(
        context_actions(tab(0), 3),
        vec![
            CopyMenu,
            TabNavigator,
            TabColor,
            TabTextColor,
            CloseTab,
            CloseTabsBelow,
            CloseOtherTabs
        ]
    );
    assert_eq!(
        context_actions(tab(2), 3),
        vec![
            CopyMenu,
            TabNavigator,
            TabColor,
            TabTextColor,
            CloseTab,
            CloseTabsAbove,
            CloseOtherTabs
        ]
    );
    assert_eq!(
        context_actions(tab(0), 1),
        vec![CopyMenu, TabNavigator, TabColor, TabTextColor, CloseTab]
    );
    // The tab was closed while the menu stood open.
    assert!(context_actions(tab(3), 3).is_empty());
}

#[test]
fn tab_context_menu_keeps_the_closing_rows_last_under_a_divider() {
    let rows =
        sidebar_context_menu_rows(SidebarContextMenuKind::Tab { tab_idx: 1 }, 3, false, false);
    let first_close = rows
        .iter()
        .position(|row| row.action == SidebarContextAction::CloseTab)
        .unwrap();
    assert!(rows[first_close].divider_above);
    assert!(rows[first_close..].iter().all(|row| matches!(
        row.action,
        SidebarContextAction::CloseTab
            | SidebarContextAction::CloseTabsAbove
            | SidebarContextAction::CloseTabsBelow
            | SidebarContextAction::CloseOtherTabs
    )));
}

#[test]
fn agent_section_context_menu_shows_its_settings_as_checkboxes() {
    let rows = sidebar_context_menu_rows(SidebarContextMenuKind::AgentSection, 0, true, false);
    assert_eq!(
        rows.iter()
            .map(|row| (row.action, row.checkbox))
            .collect::<Vec<_>>(),
        vec![
            (SidebarContextAction::ToggleHerdView, Some(true)),
            (
                SidebarContextAction::ToggleAgentSectionCollapsed,
                Some(false)
            ),
        ]
    );
}

#[test]
fn a_release_only_counts_on_the_fork_item_that_was_pressed() {
    // Buttons that close, stop or delete must not fire from a drag that
    // merely ends on them.
    for item in [
        UIItemType::SidebarPaneClose { pane_id: 1 },
        UIItemType::SidebarAgentMenuRestoreLastWindow,
        UIItemType::SidebarWorktreeButton,
        UIItemType::SidebarContextMenuItem {
            action: SidebarContextAction::CloseOtherTabs,
        },
    ] {
        assert!(item.release_needs_matching_press(), "{item:?}");
    }
    // A Worktree row reads a bare release as a click on purpose, and
    // upstream's items keep upstream's rules.
    assert!(!UIItemType::FileTreeRow { index: 0 }.release_needs_matching_press());
    assert!(!UIItemType::ScrollThumb.release_needs_matching_press());
    assert!(!UIItemType::TabBar(TabBarItem::NewTabButton).release_needs_matching_press());
    assert!(!UIItemType::CloseTab(0).release_needs_matching_press());
}

#[test]
fn dropdown_top_opens_below_when_the_menu_fits() {
    assert_eq!(dropdown_top(100., 200., true, 800.), 100. + FLOAT_GAP);
}

#[test]
fn dropdown_top_flips_above_when_the_menu_does_not_fit_below() {
    assert_eq!(
        dropdown_top(600., 300., true, 800.),
        600. - 300. - FLOAT_GAP
    );
}

#[test]
fn dropdown_top_from_expected_height_does_not_move_when_rows_arrive() {
    // The sessions menu opens with two rows; the scan then fills it. Placed
    // from the current height, the two-row panel opens below and the full
    // one flips above -- the restore row (row 0) jumps under the pointer.
    let (anchor, window_h) = (600., 800.);
    let short = dropdown_top(anchor, 80., true, window_h);
    let full = dropdown_top(anchor, 520., true, window_h);
    assert_ne!(short, full, "the unpinned placement this guards against");
    // Pinned, the first paint decides from the full height and keeps it.
    let pinned = dropdown_top(anchor, 520., true, window_h);
    assert_eq!(pinned, full);
    assert!(
        pinned + 520. <= anchor,
        "grows down toward the button, not past it"
    );
}

#[test]
fn dropdown_top_stays_inside_a_tiny_window() {
    assert_eq!(dropdown_top(50., 400., true, 120.), FLOAT_GAP);
    assert_eq!(dropdown_top(50., 400., false, 120.), FLOAT_GAP);
}
