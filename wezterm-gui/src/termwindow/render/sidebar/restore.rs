//! Reopening the last session: what a window records about its agents (and
//! shells), and how a restore brings them back.

use super::*;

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
pub(super) fn window_agent_sessions(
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
pub(super) fn split_first_percent(first_cells: usize, second_cells: usize) -> u8 {
    let total = first_cells + second_cells + 1;
    let percent = (first_cells * 100 + total / 2) / total;
    tgz_last_session::clamp_split_percent(percent.min(100) as u8)
}

/// A tab's mux pane tree as a [`LayoutTree`] of pane ids.
pub(super) fn pane_layout_tree(node: &mux::tab::PaneNode) -> Option<LayoutTree<PaneId>> {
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
pub(super) fn window_agent_layout(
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

/// The restore row's text, e.g. `"Reopen last session (7 agents, 2 windows)"`.
///
/// Pure so the pluralisation is testable without a window.
pub(super) fn restore_row_label(
    set: &tgz_last_session::LastWindowSet,
    with_shells: bool,
) -> String {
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

/// Decide which snapshot entries are worth spawning.
///
/// Pure — no config handle, no mux, no filesystem — so the cap, the dedup and the
/// id gate are testable. Per-entry rejections are *counted*, never fatal: one
/// uninstalled vendor must not cost the user the other five sessions.
pub(super) fn plan_session_restore(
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
pub(super) fn restore_tab_plans<T>(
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

impl crate::TermWindow {
    /// How many sessions one restore click may reopen.
    pub(super) fn agent_restore_limit(&self) -> usize {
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
    pub(super) fn shell_restore_spawn(&self, entry: &SnapshotSession) -> Option<SpawnCommand> {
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
    pub(super) fn record_agent_window_sessions(
        &mut self,
        agents: &[HerdAgent],
        tab_panes: &[Vec<PaneId>],
    ) {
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
    pub(super) fn window_shell_entries(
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

    /// Say, once per change, which agent panes the snapshot cannot record.
    ///
    /// A pane the herd recognises as an agent but that carries no session id
    /// (or no cwd) is silently missing from "Reopen last window". Logged when
    /// that set changes, never per frame, so the next "it only restored one of
    /// them" explains itself.
    pub(super) fn log_unrecorded_agent_panes(&mut self, agents: &[HerdAgent]) {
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
}
