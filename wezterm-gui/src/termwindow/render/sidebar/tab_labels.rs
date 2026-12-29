//! What a tab row says: its title, metadata line, ports, pull request and worktree.

use super::*;

impl crate::TermWindow {
    /// The active pane of tab `tab_idx`, with its domain name.
    pub(super) fn tab_active_pane_and_domain(
        &self,
        tab_idx: usize,
    ) -> Option<(Arc<dyn Pane>, String)> {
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

    /// A tab's title, its metadata lines, and the git branch among them (if
    /// `sidebar_tab_metadata` shows it), which the row draws apart.
    pub(super) fn sidebar_tab_labels(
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
    pub(super) fn tab_listening_ports(&self, tab_id: mux::tab::TabId) -> Vec<u16> {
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
    pub(super) fn tab_pull_request(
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
}
