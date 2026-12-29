//! Starting and resuming agents: where they open, which domain and folder
//! they get, and the argv that runs them.

use super::*;

/// The distro a resolved spawn domain runs in, or `None` when the domain is
/// not a WSL domain (or cannot be named).
pub(super) fn spawn_domain_distro(
    domain: &SpawnTabDomain,
    config: &config::ConfigHandle,
) -> Option<String> {
    match domain {
        SpawnTabDomain::DomainName(name) => wsl_paths::distro_for_domain(name, config),
        _ => None,
    }
}

/// Move the start directory of a [`wsl_paths::wsl_exec_argv`] spawn into its
/// argv as `wsl.exe --cd`, returning the cwd the spawn itself should keep.
///
/// That spawn runs on the local domain, whose own cwd cannot carry a Linux
/// directory: it is not a directory from this process, so the Windows spawn
/// quietly falls back to the profile directory. The directory goes to `--cd`
/// in its Windows form (`C:\…`, or the `\\wsl.localhost\` share), the same
/// form the WSL-domain resume hands `wsl.exe --cd` — a bare Linux path there
/// was seen to hang it — or as `~` when it has no Windows form. Any other argv
/// is returned unchanged with its cwd.
pub(super) fn wsl_exec_start_dir(argv: &mut Vec<String>, cwd: Option<PathBuf>) -> Option<PathBuf> {
    let Some(distro) = wsl_paths::wsl_exec_distro(argv).map(str::to_string) else {
        return cwd;
    };
    let dir = cwd
        .as_ref()
        .map(|cwd| cwd.to_string_lossy().into_owned())
        .and_then(|cwd| {
            if cwd.starts_with('/') {
                wsl_paths::wsl_to_windows(&cwd, &distro)
                    .map(|path| path.to_string_lossy().into_owned())
            } else {
                Some(cwd)
            }
        })
        .unwrap_or_else(|| wsl_paths::WSL_HOME_CWD.to_string());
    wsl_paths::set_wsl_exec_cwd(argv, &dir);
    None
}

impl crate::TermWindow {
    /// `command` (a resume or attach template) resolved for spawning: on this
    /// machine when its program is installed here, else inside the WSL distro
    /// that has it, together with the domain it must spawn into.
    pub(super) fn resolve_agent_command_anywhere(
        &self,
        command: Option<&Vec<String>>,
        values: &AgentActionTemplateValues,
    ) -> Option<(Vec<String>, Option<SpawnTabDomain>)> {
        if let Some(argv) = resolve_agent_command(command, values) {
            return Some((argv, None));
        }
        self.resolve_agent_command_in_distro(command, values, None)
    }

    /// `command` resolved inside a WSL distro that has its program: `distro`
    /// when given, else whichever distro the probe found it in.
    pub(super) fn resolve_agent_command_in_distro(
        &self,
        command: Option<&Vec<String>>,
        values: &AgentActionTemplateValues,
        distro: Option<&str>,
    ) -> Option<(Vec<String>, Option<SpawnTabDomain>)> {
        let argv = expand_agent_command(command, values)?;
        let hits = self.wsl_agent_hits();
        let Some(hit) = hits
            .get(argv.first()?.trim())
            .filter(|hit| distro.map_or(true, |distro| hit.distro.eq_ignore_ascii_case(distro)))
        else {
            // The probe keeps one distro per program, so a CLI installed in two
            // distros is only "found" in one of them. A session recorded in the
            // other is proof enough that its CLI is there too: reach it through
            // that distro's domain, started as from a login shell.
            let distro = distro?;
            let domain = self.wsl_domain_name_for_distro(distro)?;
            return Some((
                wsl_paths::launch_wrap(argv),
                Some(SpawnTabDomain::DomainName(domain)),
            ));
        };
        let wrapped = wsl_paths::launch_wrap(argv);
        Some(match self.wsl_domain_name_for_distro(&hit.distro) {
            Some(domain) => (wrapped, Some(SpawnTabDomain::DomainName(domain))),
            // See `agent_launcher_entries`: no domain opens that distro, so
            // go through `wsl.exe` from the local domain.
            None => (
                wsl_paths::wsl_exec_argv(&hit.distro, wrapped),
                Some(SpawnTabDomain::DomainName("local".to_string())),
            ),
        })
    }

    /// The resume command for a session recorded under `origin`.
    ///
    /// A session found inside a WSL distro resumes inside that distro even when
    /// the CLI is also installed on this machine: the host install keeps its
    /// own session store and has never heard of it. Only when the distro's CLI
    /// is not (yet) known does it fall back to wherever the CLI is.
    pub(super) fn resolve_agent_resume_anywhere(
        &self,
        adapter: &AgentAdapterConfig,
        values: &AgentActionTemplateValues,
        origin: &SessionOrigin,
    ) -> Option<(Vec<String>, Option<SpawnTabDomain>)> {
        let command = agent_resume_template(adapter, values);
        if let Some(distro) = origin.distro() {
            if let Some(found) = self.resolve_agent_command_in_distro(command, values, Some(distro))
            {
                return Some(found);
            }
        }
        self.resolve_agent_command_anywhere(command, values)
    }

    pub(super) fn resolve_agent_attach_anywhere(
        &self,
        adapter: &AgentAdapterConfig,
        values: &AgentActionTemplateValues,
    ) -> Option<(Vec<String>, Option<SpawnTabDomain>)> {
        self.resolve_agent_command_anywhere(adapter.attach_command.as_ref(), values)
    }

    /// Directory a launched agent should start in, honoring the sticky
    /// project-root toggle and the target domain. `None` means "let the domain
    /// decide".
    ///
    /// A launch into a WSL distro starts in the Linux home (`~`, like a new tab
    /// there) when the source pane's directory says nothing about where the
    /// user is — see [`wsl_paths::wsl_launch_home`]. `None` would not do that:
    /// a spawn with an explicit command applies the global `default_cwd`, not
    /// the WSL domain's `~`, so `wsl.exe` would start in the Windows profile.
    pub(super) fn agent_launch_cwd(
        &self,
        target: &SpawnTabDomain,
        forced_local: bool,
        argv: &[String],
    ) -> Option<PathBuf> {
        let target_is_wsl = spawn_domain_distro(target, &self.config).is_some()
            || wsl_paths::wsl_exec_distro(argv).is_some();
        if forced_local {
            // The active pane's directory names a path on the remote host and
            // means nothing here, so borrow the newest local pane's directory
            // instead. With no local pane to borrow from, fall back to the home
            // directory rather than letting the domain inherit a remote path.
            let raw = self
                .newest_local_pane_cwd()
                .unwrap_or_else(|| config::HOME_DIR.clone())
                .to_string_lossy()
                .into_owned();
            if target_is_wsl {
                if let Some(home) = wsl_paths::wsl_launch_home(Some(&raw), false, &config::HOME_DIR)
                {
                    return Some(home);
                }
            }
            let cwd = if self.agent_launcher_project_root {
                self.project_root_for(&raw, None)
            } else {
                PathBuf::from(raw)
            };
            return Some(cwd);
        }

        // An agent pane in a distro knows its directory only from its session.
        let raw = self
            .wsl_active_pane_session_cwd()
            .map(|cwd| cwd.to_string_lossy().into_owned())
            .or_else(|| crate::termwindow::composer::active_pane_cwd(self));
        let source_distro = self
            .active_pane_domain_name()
            .and_then(|name| wsl_paths::distro_for_domain(&name, &self.config));
        if target_is_wsl {
            if let Some(home) = wsl_paths::wsl_launch_home(
                raw.as_deref(),
                source_distro.is_some(),
                &config::HOME_DIR,
            ) {
                return Some(home);
            }
        }
        let raw = raw?;

        let cwd = if self.agent_launcher_project_root {
            // Falls back to the pane directory when the pane is not inside a
            // project; refusing to launch would be worse than launching here.
            self.project_root_for(&raw, source_distro.as_deref())
        } else {
            PathBuf::from(raw)
        };

        self.translate_cwd_for_domain(cwd, target)
    }

    /// Start a fresh agent session, placed per `agent_ui.launcher` config
    /// (a new tab, a split, or a split that gets zoomed), the Alt-click
    /// inversion, and — for the second and later agent in a tab — the tile
    /// policy that spreads repeat launches across an even-ish grid instead
    /// of nondeterministically halving whatever pane a previous launch made
    /// active.
    ///
    /// `override_target` is the explicit target chosen from the launcher's
    /// submenu (Split pane / Fullscreen / New tab); it wins over both the
    /// configured `open_in` and the Alt-click inversion. Pass `None` for the
    /// plain-click/Alt-click path.
    ///
    /// The argv comes only from config (built-in defaults or user Lua), never
    /// from pane text, and the action is always user-initiated — so unlike
    /// Resume/Attach this is deliberately not gated by
    /// `agent_ui.enable_control_actions`.
    pub fn launch_agent(
        &mut self,
        entry: &AgentLauncherEntry,
        override_target: Option<AgentLaunchTarget>,
        invert_target: bool,
    ) {
        if entry.argv.is_empty() {
            return;
        }
        let forced_local = self.agent_launch_forced_local();
        // Passing cwd explicitly is required: `Mux::resolve_cwd` would
        // otherwise inherit the pane directory, ignore project-root mode, and
        // drop the cwd entirely whenever the target domain differs.
        let domain = self.agent_launch_domain(entry, forced_local);
        let cwd = self.agent_launch_cwd(&domain, forced_local, &entry.argv);
        let mut argv = entry.argv.clone();
        let cwd = wsl_exec_start_dir(&mut argv, cwd);
        #[cfg(tgz_tower)]
        if let Some(why) =
            crate::termwindow::tgz_tower::launch_refusal(&entry.adapter_id, cwd.as_deref())
        {
            crate::termwindow::tgz_notify::status(wezterm_toast_notification::ToastNotification {
                title: "Agent not started".to_string(),
                message: why,
                url: None,
                timeout: Some(std::time::Duration::from_secs(8)),
            });
            return;
        }
        let placement = self.agent_launch_placement(invert_target, override_target);
        // A configured per-adapter title wins over the derived
        // "Claude agent"-style label; both become the pane's spawn title,
        // which is what names a tab whose foreground process is the wslhost
        // shim (any WSL-hosted agent on Windows).
        let adapter = self.agent_adapter_config_by_id(Some(&entry.adapter_id));
        let label = adapter
            .as_ref()
            .and_then(|adapter| adapter.tab_title.clone())
            .unwrap_or_else(|| format!("{} agent", entry.label));
        self.spawn_agent(
            SpawnCommand {
                label: Some(label),
                args: Some(argv),
                cwd,
                domain,
                ..Default::default()
            },
            placement,
        );
    }

    /// [`Self::launch_agent_in_worktree`] for the adapter with this id.
    pub fn launch_agent_in_worktree_by_id(&mut self, adapter_id: &str) {
        let entry = self
            .agent_launcher_entries()
            .iter()
            .find(|entry| entry.adapter_id == adapter_id)
            .cloned();
        if let Some(entry) = entry {
            self.launch_agent_in_worktree(&entry);
        }
    }

    /// Start a fresh agent in a new tab, on a new branch checked out in a new
    /// `git worktree` of the repository the launch would otherwise start in.
    ///
    /// The worktree is made by a script that runs first in the new pane (see
    /// `tgz_worktree`), so this blocks on nothing and works the same in a WSL
    /// distro or over SSH. Same trust model as [`Self::launch_agent`]: argv
    /// from config, a click to start it, and a branch name built here.
    pub fn launch_agent_in_worktree(&mut self, entry: &AgentLauncherEntry) {
        let settings = &self.config.agent_ui.launcher.worktree;
        if !settings.enabled || entry.argv.is_empty() {
            return;
        }
        let forced_local = self.agent_launch_forced_local();
        let domain = self.agent_launch_domain(entry, forced_local);
        let cwd = self.agent_launch_cwd(&domain, forced_local, &entry.argv);
        let branch = crate::termwindow::tgz_worktree::branch_name(
            &settings.branch_prefix,
            &entry.adapter_id,
            &crate::termwindow::tgz_worktree::branch_stamp_now(),
        );
        // On Windows only the local domain runs a Windows shell; WSL and SSH
        // domains have `sh`. A `wsl.exe` launch is recognised from its argv.
        let target_is_posix = !cfg!(windows) || !self.spawn_domain_is_local(&domain);
        let Some(mut argv) = crate::termwindow::tgz_worktree::launch_argv(
            &entry.argv,
            &branch,
            settings.root.as_deref(),
            target_is_posix,
        ) else {
            crate::termwindow::tgz_notify::status(wezterm_toast_notification::ToastNotification {
                title: "Worktree".to_string(),
                message: "A new worktree needs a POSIX shell: launch the agent in WSL, \
                          or on macOS or Linux."
                    .to_string(),
                url: None,
                timeout: Some(Duration::from_secs(6)),
            });
            return;
        };
        let cwd = wsl_exec_start_dir(&mut argv, cwd);
        let adapter = self.agent_adapter_config_by_id(Some(&entry.adapter_id));
        let label = adapter
            .as_ref()
            .and_then(|adapter| adapter.tab_title.clone())
            .unwrap_or_else(|| format!("{} agent", entry.label));
        log::info!(
            "worktree launch {}: branch {branch}, domain {domain:?}, cwd {cwd:?}",
            entry.adapter_id
        );
        self.spawn_agent(
            SpawnCommand {
                label: Some(format!("{label} \u{b7} {branch}")),
                args: Some(argv),
                cwd,
                domain,
                ..Default::default()
            },
            agent_launch::AgentPlacement::NewTab,
        );
    }

    /// Whether `domain` spawns on this machine's own shell, the `local`
    /// domain, rather than in a WSL distro or on a remote host.
    pub(super) fn spawn_domain_is_local(&self, domain: &SpawnTabDomain) -> bool {
        let mux = Mux::get();
        let name = match domain {
            SpawnTabDomain::DomainName(name) => Some(name.clone()),
            SpawnTabDomain::DomainId(id) => mux
                .get_domain(*id)
                .map(|domain| domain.domain_name().to_string()),
            SpawnTabDomain::CurrentPaneDomain => self.active_pane_domain_name(),
            SpawnTabDomain::DefaultDomain => Some(mux.default_domain().domain_name().to_string()),
        };
        name.map_or(true, |name| name == "local")
    }

    /// Resolve `agent_ui.launcher.open_in` (plus the Alt-click inversion or
    /// an explicit submenu override) into a concrete `AgentPlacement`,
    /// using the active tab's current panes for tiling geometry.
    pub(super) fn agent_launch_placement(
        &self,
        invert_target: bool,
        override_target: Option<AgentLaunchTarget>,
    ) -> agent_launch::AgentPlacement {
        let launcher = &self.config.agent_ui.launcher;
        let target =
            agent_launch::resolve_launch_target(launcher.open_in, invert_target, override_target);

        let mux = Mux::get();
        let Some(tab) = mux.get_active_tab_for_window(self.mux_window_id) else {
            return agent_launch::AgentPlacement::NewTab;
        };
        let Some(active_pane) = tab.get_active_pane() else {
            return agent_launch::AgentPlacement::NewTab;
        };

        // A pane half narrower than this or shorter than this is not worth
        // tiling into; the launch falls back to a new tab instead.
        const MIN_TILE_COLUMNS: usize = 40;
        const MIN_TILE_ROWS: usize = 12;
        let cell_width = self.render_metrics.cell_size.width as usize;
        let cell_height = self.render_metrics.cell_size.height as usize;

        let eligible_panes: Vec<agent_launch::PaneGeom> = tab
            .iter_panes_ignoring_zoom()
            .into_iter()
            // Neither utility pane is a place to put an agent: the worktree
            // picker is already a narrow column, and splitting the insight pane
            // would hide half of the very list you launched from.
            .filter(|pos| !is_worktree_pane(&pos.pane))
            .map(|pos| agent_launch::PaneGeom {
                pane_id: pos.pane.pane_id(),
                index: pos.index,
                pixel_width: pos.pixel_width,
                pixel_height: pos.pixel_height,
            })
            .collect();

        agent_launch::agent_placement(
            target,
            launcher.tile,
            match launcher.split_direction {
                AgentSplitDirection::Horizontal => SplitDirection::Horizontal,
                AgentSplitDirection::Vertical => SplitDirection::Vertical,
            },
            launcher.split_size_percent,
            launcher.max_panes_per_tab,
            active_pane.pane_id(),
            &eligible_panes,
            cell_width * MIN_TILE_COLUMNS,
            cell_height * MIN_TILE_ROWS,
        )
    }

    /// Build the spawn for a resume, or `None` when this session cannot be
    /// resumed.
    ///
    /// The one place a resume argv is constructed, so the id gate, the adapter
    /// lookup, the domain choice and the cwd translation cannot drift apart
    /// between the single-row click and a batch restore.
    ///
    /// `quiet` suppresses the per-session toast: a batch reports once at the end
    /// rather than once per skipped session.
    pub(super) fn agent_resume_spawn_command(
        &self,
        adapter_id: &str,
        session_id: &str,
        session_cwd: PathBuf,
        session_title: Option<&str>,
        origin: &SessionOrigin,
        quiet: bool,
    ) -> Option<SpawnCommand> {
        // Ids reach argv as their own element. The transcript scan gates its own
        // ids, but the last-session snapshot is a file under `$HOME` like any
        // other, and this is the last place before argv that can still say no.
        if !crate::agent_herd::sessions::session_id_is_sane(session_id) {
            log::warn!("refusing to resume session id {session_id:?}: unsafe for argv");
            return None;
        }
        let adapter = self.agent_adapter_config_by_id(Some(adapter_id))?;
        let label = adapter_label(&adapter, adapter_id);
        let values = AgentActionTemplateValues {
            session_id: Some(session_id.to_string()),
            cwd: Some(session_cwd.clone()),
            home: dirs_next::home_dir(),
            attach_url: None,
        };
        let Some((mut argv, wsl_domain)) =
            self.resolve_agent_resume_anywhere(&adapter, &values, origin)
        else {
            if !quiet {
                crate::termwindow::tgz_notify::status(
                    wezterm_toast_notification::ToastNotification {
                        title: "Agent resume".to_string(),
                        message: format!("{label} has no resume command, or it is not on PATH"),
                        url: None,
                        timeout: Some(Duration::from_millis(2600)),
                    },
                );
            }
            return None;
        };

        let forced_local = self.agent_launch_forced_local();
        let domain = match (
            wsl_domain,
            self.agent_launcher_entries()
                .iter()
                .find(|entry| entry.adapter_id == adapter_id),
        ) {
            // Only that distro has the CLI; nowhere else can run it.
            (Some(domain), _) => domain,
            (None, Some(entry)) => self.agent_launch_domain(entry, forced_local),
            // The agent is resumable but not installed as a launcher entry;
            // fall back to the active pane's domain rather than refusing.
            (None, None) => SpawnTabDomain::CurrentPaneDomain,
        };
        let mut cwd = self.translate_cwd_for_domain(session_cwd, &domain);
        // The snapshot records the session's own view of the directory: a
        // Linux path for a session that ran inside a distro. When that spawn
        // goes back into a distro, `wsl.exe --cd` must be handed the Windows
        // form — it translates Windows paths itself, while a Linux path is
        // not a directory from this process and hangs `wsl.exe --cd`.
        if cwd
            .as_ref()
            .is_some_and(|path| path.to_string_lossy().starts_with('/'))
        {
            if let Some(distro) = spawn_domain_distro(&domain, &self.config) {
                let linux_path = cwd.as_ref().unwrap().to_string_lossy().to_string();
                if let Some(windows_form) = wsl_paths::wsl_to_windows(&linux_path, &distro) {
                    cwd = Some(windows_form);
                }
            }
        }
        // The `wsl.exe` fallback (no registered domain for the distro) gets the
        // directory as `--cd`; the local domain could not hand it over. The
        // session's own path is the right one there, before any translation
        // for the active pane's domain.
        if wsl_paths::wsl_exec_distro(&argv).is_some() {
            cwd = wsl_exec_start_dir(&mut argv, Some(values.cwd.clone().unwrap_or_default()));
        }
        // A wrong start directory is exactly what Claude answers with "This
        // conversation is from a different directory", so say where it went.
        log::info!(
            "resume {adapter_id} {session_id}: domain {domain:?}, cwd {cwd:?}, origin {origin:?}"
        );
        Some(SpawnCommand {
            label: Some(resume_tab_title(session_title, session_id, &label)),
            args: Some(argv),
            cwd,
            domain,
            ..Default::default()
        })
    }

    /// Launch the agent with the given adapter id, if it is still installed.
    pub fn launch_agent_by_id(
        &mut self,
        adapter_id: &str,
        target: Option<AgentLaunchTarget>,
        invert_target: bool,
    ) {
        let entry = self
            .agent_launcher_entries()
            .iter()
            .find(|entry| entry.adapter_id == adapter_id)
            .cloned();
        if let Some(entry) = entry {
            self.launch_agent(&entry, target, invert_target);
        }
    }
}
