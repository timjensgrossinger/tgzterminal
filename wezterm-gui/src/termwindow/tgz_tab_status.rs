//! What a sidebar tab row can say about the work in it beyond its folder and
//! branch: the TCP ports its programs listen on (`sidebar_show_ports`) and the
//! pull request of its branch (`sidebar_show_pr_status`).
//!
//! Both answers come from programs (`lsof`, `netstat`, `gh`) or `/proc`, so
//! they are only ever produced on a worker thread. Paint reads the last answer
//! from a cache here and at most starts one refresh; it never waits.

use mux::pane::{CachePolicy, Pane};
use mux::tab::TabId;
use mux::Mux;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

/// How often the machine's listening sockets are re-read while a sidebar asks.
pub const PORTS_TTL: Duration = Duration::from_secs(5);
/// How long a pull request answer (including "none") is kept.
pub const PR_TTL: Duration = Duration::from_secs(60);
/// A probe that has not reported after this long no longer blocks the next.
const PROBE_WATCHDOG: Duration = Duration::from_secs(30);
/// Ports shown on one row; more would push the rest of the line out.
pub const MAX_PORTS_SHOWN: usize = 3;

fn background_command(program: &str) -> Command {
    let mut command = Command::new(program);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // No console flashing up on every refresh.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

// ---------------------------------------------------------------------------
// Listening ports

#[derive(Default)]
struct PortCache {
    /// Listening ports by tab, from the last completed probe.
    by_tab: HashMap<TabId, Vec<u16>>,
    probed_at: Option<Instant>,
    started_at: Option<Instant>,
}

static PORTS: LazyLock<Mutex<PortCache>> = LazyLock::new(Default::default);

/// Every tab of every window with its panes, for one port probe.
pub fn all_tab_panes() -> Vec<(TabId, Vec<Arc<dyn Pane>>)> {
    let mux = Mux::get();
    mux.iter_windows()
        .into_iter()
        .filter_map(|id| mux.get_window(id))
        .flat_map(|window| {
            window
                .iter_tabs()
                .map(|tab| {
                    let panes = tab
                        .iter_panes_ignoring_zoom()
                        .into_iter()
                        .map(|pos| pos.pane)
                        .collect();
                    (tab.tab_id(), panes)
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The ports the programs of tab `tab_id` listen on, ascending, from the last
/// probe. When that probe is older than [`PORTS_TTL`], `gather` is asked for
/// every tab's panes and a refresh starts; the flag says so, so the caller can
/// ask for a frame to show it.
///
/// Each pane's process tree is read on the worker thread too: on macOS and
/// Linux that read walks every process of the machine, far too slow for paint.
pub fn tab_ports(
    tab_id: TabId,
    gather: impl FnOnce() -> Vec<(TabId, Vec<Arc<dyn Pane>>)>,
) -> (Vec<u16>, bool) {
    let mut cache = PORTS.lock().unwrap();
    let now = Instant::now();
    let stale = cache
        .probed_at
        .map_or(true, |at| now.duration_since(at) >= PORTS_TTL);
    let running = cache
        .started_at
        .is_some_and(|at| now.duration_since(at) < PROBE_WATCHDOG);
    let kick = stale && !running;
    if kick {
        cache.started_at = Some(now);
        let tabs = gather();
        let spawned = std::thread::Builder::new()
            .name("tab-ports-probe".into())
            .spawn(move || {
                let table = listening_ports_by_pid();
                let by_tab = tabs
                    .into_iter()
                    .map(|(tab_id, panes)| {
                        let mut pids = HashSet::new();
                        for pane in panes {
                            if let Some(info) =
                                pane.get_foreground_process_info(CachePolicy::AllowStale)
                            {
                                collect_pids(&info, &mut pids);
                            }
                        }
                        let ports: BTreeSet<u16> = pids
                            .iter()
                            .filter_map(|pid| table.get(pid))
                            .flatten()
                            .copied()
                            .collect();
                        (tab_id, ports.into_iter().collect())
                    })
                    .collect();
                let mut cache = PORTS.lock().unwrap();
                cache.by_tab = by_tab;
                cache.probed_at = Some(Instant::now());
                cache.started_at = None;
            });
        if spawned.is_err() {
            cache.started_at = None;
        }
    }
    (cache.by_tab.get(&tab_id).cloned().unwrap_or_default(), kick)
}

/// Every listening TCP port on this machine that the user may see, by pid.
/// Empty when the probe tool is missing or fails.
fn listening_ports_by_pid() -> HashMap<u32, BTreeSet<u16>> {
    if cfg!(windows) {
        return run_stdout(background_command("netstat").args(["-ano", "-p", "TCP"]))
            .map(|out| parse_netstat(&out))
            .unwrap_or_default();
    }
    if cfg!(target_os = "linux") {
        if let Some(found) = proc_listening_ports() {
            return found;
        }
    }
    run_stdout(background_command("lsof").args(["-nP", "-iTCP", "-sTCP:LISTEN", "-Fpn"]))
        .map(|out| parse_lsof(&out))
        .unwrap_or_default()
}

fn run_stdout(command: &mut Command) -> Option<String> {
    let output = command.output().ok()?;
    // lsof exits 1 when nothing matched, which is not an error here.
    Some(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// `lsof -Fpn` output: a `p<pid>` line, then one `n<addr>:<port>` line per
/// socket of that process.
pub(crate) fn parse_lsof(output: &str) -> HashMap<u32, BTreeSet<u16>> {
    let mut found: HashMap<u32, BTreeSet<u16>> = HashMap::new();
    let mut pid = None;
    for line in output.lines() {
        if let Some(value) = line.strip_prefix('p') {
            pid = value.trim().parse().ok();
        } else if let (Some(value), Some(pid)) = (line.strip_prefix('n'), pid) {
            if let Some(port) = port_of_address(value) {
                found.entry(pid).or_default().insert(port);
            }
        }
    }
    found
}

/// `netstat -ano -p TCP` (Windows): `TCP <local> <remote> LISTENING <pid>`.
pub(crate) fn parse_netstat(output: &str) -> HashMap<u32, BTreeSet<u16>> {
    let mut found: HashMap<u32, BTreeSet<u16>> = HashMap::new();
    for line in output.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if let [proto, local, _remote, state, pid] = fields.as_slice() {
            if !proto.eq_ignore_ascii_case("TCP") || !state.eq_ignore_ascii_case("LISTENING") {
                continue;
            }
            if let (Some(port), Ok(pid)) = (port_of_address(local), pid.parse::<u32>()) {
                if pid != 0 {
                    found.entry(pid).or_default().insert(port);
                }
            }
        }
    }
    found
}

/// The port after the last `:` of `127.0.0.1:3000`, `[::1]:3000` or
/// `*:3000`; `None` for a wildcard or unparsable port.
fn port_of_address(address: &str) -> Option<u16> {
    let port = address.trim().rsplit(':').next()?;
    port.parse().ok().filter(|port| *port != 0)
}

/// Listening sockets from `/proc/net/tcp{,6}` (state `0A`), by inode.
pub(crate) fn parse_proc_net_tcp(table: &str) -> HashMap<u64, u16> {
    let mut found = HashMap::new();
    for line in table.lines().skip(1) {
        let fields: Vec<&str> = line.split_whitespace().collect();
        // sl local_address rem_address st tx:rx tr:when retrnsmt uid timeout inode
        if fields.len() < 10 || fields[3] != "0A" {
            continue;
        }
        let Some(port) = fields[1]
            .rsplit(':')
            .next()
            .and_then(|hex| u16::from_str_radix(hex, 16).ok())
            .filter(|port| *port != 0)
        else {
            continue;
        };
        if let Ok(inode) = fields[9].parse::<u64>() {
            found.insert(inode, port);
        }
    }
    found
}

/// Linux without `lsof`: listening inodes from `/proc/net`, matched against
/// the socket fds of every process this user can read.
fn proc_listening_ports() -> Option<HashMap<u32, BTreeSet<u16>>> {
    let mut inodes = HashMap::new();
    for table in ["/proc/net/tcp", "/proc/net/tcp6"] {
        if let Ok(text) = std::fs::read_to_string(table) {
            inodes.extend(parse_proc_net_tcp(&text));
        }
    }
    if inodes.is_empty() {
        return None;
    }
    let mut found: HashMap<u32, BTreeSet<u16>> = HashMap::new();
    for entry in std::fs::read_dir("/proc").ok()?.flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|n| n.parse::<u32>().ok())
        else {
            continue;
        };
        let Ok(fds) = std::fs::read_dir(entry.path().join("fd")) else {
            continue;
        };
        for fd in fds.flatten() {
            let Ok(target) = std::fs::read_link(fd.path()) else {
                continue;
            };
            let target = target.to_string_lossy();
            let Some(inode) = target
                .strip_prefix("socket:[")
                .and_then(|rest| rest.strip_suffix(']'))
                .and_then(|n| n.parse::<u64>().ok())
            else {
                continue;
            };
            if let Some(port) = inodes.get(&inode) {
                found.entry(pid).or_default().insert(*port);
            }
        }
    }
    Some(found)
}

/// `:3000 :5173`, at most [`MAX_PORTS_SHOWN`] of them, with `+N` for the rest.
pub fn ports_label(ports: &[u16]) -> Option<String> {
    if ports.is_empty() {
        return None;
    }
    let mut parts: Vec<String> = ports
        .iter()
        .take(MAX_PORTS_SHOWN)
        .map(|port| format!(":{port}"))
        .collect();
    if ports.len() > MAX_PORTS_SHOWN {
        parts.push(format!("+{}", ports.len() - MAX_PORTS_SHOWN));
    }
    Some(parts.join(" "))
}

// ---------------------------------------------------------------------------
// Pull request status

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrState {
    Open,
    Draft,
    Merged,
    Closed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrChecks {
    None,
    Passing,
    Pending,
    Failing,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrStatus {
    pub number: u64,
    pub url: String,
    pub state: PrState,
    pub checks: PrChecks,
}

impl PrStatus {
    /// The metadata-line text, e.g. `PR #12 open` or `PR #12 checks failing`.
    pub fn label(&self) -> String {
        let what = match (self.state, self.checks) {
            (PrState::Merged, _) => "merged",
            (PrState::Closed, _) => "closed",
            (_, PrChecks::Failing) => "checks failing",
            (PrState::Draft, _) => "draft",
            (PrState::Open, PrChecks::Pending) => "checks running",
            (PrState::Open, _) => "open",
        };
        format!("PR #{} {what}", self.number)
    }
}

/// `gh pr view --json number,url,state,isDraft,statusCheckRollup`.
pub(crate) fn parse_gh_pr(json: &str) -> Option<PrStatus> {
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    let number = value.get("number")?.as_u64()?;
    let url = value.get("url")?.as_str()?.to_string();
    // Only a GitHub URL is ever opened from a click.
    if !url.starts_with("https://") {
        return None;
    }
    let draft = value
        .get("isDraft")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let state = match value.get("state")?.as_str()? {
        "MERGED" => PrState::Merged,
        "CLOSED" => PrState::Closed,
        _ if draft => PrState::Draft,
        _ => PrState::Open,
    };
    let mut checks = PrChecks::None;
    for check in value
        .get("statusCheckRollup")
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
    {
        // CheckRun: status + conclusion; StatusContext: state.
        let field = |name: &str| check.get(name).and_then(|v| v.as_str()).unwrap_or("");
        let verdict = match (field("status"), field("conclusion"), field("state")) {
            (
                _,
                "FAILURE" | "TIMED_OUT" | "CANCELLED" | "ACTION_REQUIRED" | "STARTUP_FAILURE",
                _,
            )
            | (_, _, "FAILURE" | "ERROR") => PrChecks::Failing,
            ("QUEUED" | "IN_PROGRESS" | "WAITING" | "PENDING" | "REQUESTED", _, _)
            | (_, _, "PENDING" | "EXPECTED") => PrChecks::Pending,
            _ => PrChecks::Passing,
        };
        checks = match (checks, verdict) {
            (PrChecks::Failing, _) | (_, PrChecks::Failing) => PrChecks::Failing,
            (PrChecks::Pending, _) | (_, PrChecks::Pending) => PrChecks::Pending,
            _ => PrChecks::Passing,
        };
    }
    Some(PrStatus {
        number,
        url,
        state,
        checks,
    })
}

#[derive(Default)]
struct PrCache {
    entries: HashMap<(PathBuf, String), (Instant, Option<PrStatus>)>,
    in_flight: HashMap<(PathBuf, String), Instant>,
}

static PRS: LazyLock<Mutex<PrCache>> = LazyLock::new(Default::default);

/// The pull request whose head is `branch`, as `gh` sees it from `repo_dir`.
/// The last answer, with a refresh started when it is older than [`PR_TTL`].
/// `gh` is the resolved path of the GitHub CLI. The flag says a refresh
/// started.
pub fn pr_for(gh: &Path, repo_dir: &Path, branch: &str) -> (Option<PrStatus>, bool) {
    // A detached head reads as a short hash, which has no pull request; a
    // name that looks like an option never reaches argv.
    if branch.is_empty() || branch.starts_with('-') {
        return (None, false);
    }
    let key = (repo_dir.to_path_buf(), branch.to_string());
    let now = Instant::now();
    let mut cache = PRS.lock().unwrap();
    let cached = cache.entries.get(&key).cloned();
    let fresh = cached
        .as_ref()
        .is_some_and(|(at, _)| now.duration_since(*at) < PR_TTL);
    let running = cache
        .in_flight
        .get(&key)
        .is_some_and(|at| now.duration_since(*at) < PROBE_WATCHDOG);
    let kick = !fresh && !running;
    if kick {
        if cache.entries.len() > 256 {
            cache.entries.clear();
        }
        cache.in_flight.insert(key.clone(), now);
        let gh = gh.to_path_buf();
        let spawned = std::thread::Builder::new()
            .name("tab-pr-probe".into())
            .spawn(move || {
                let answer = run_stdout(
                    background_command(&gh.to_string_lossy())
                        .current_dir(&key.0)
                        .args([
                            "pr",
                            "view",
                            &key.1,
                            "--json",
                            "number,url,state,isDraft,statusCheckRollup",
                        ]),
                )
                .and_then(|out| parse_gh_pr(&out));
                let mut cache = PRS.lock().unwrap();
                cache.in_flight.remove(&key);
                cache.entries.insert(key, (Instant::now(), answer));
            });
        if spawned.is_err() {
            cache
                .in_flight
                .remove(&(repo_dir.to_path_buf(), branch.to_string()));
        }
    }
    (cached.and_then(|(_, answer)| answer), kick)
}

/// Every pid in `info`'s process tree.
pub fn collect_pids(info: &procinfo::LocalProcessInfo, out: &mut HashSet<u32>) {
    out.insert(info.pid);
    for child in info.children.values() {
        collect_pids(child, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lsof_output_maps_pids_to_ports() {
        let out = "p123\nf10\nn*:3000\nn[::1]:3000\np456\nn127.0.0.1:5173\nn127.0.0.1:9229\n";
        let found = parse_lsof(out);
        assert_eq!(found[&123].iter().copied().collect::<Vec<_>>(), vec![3000]);
        assert_eq!(
            found[&456].iter().copied().collect::<Vec<_>>(),
            vec![5173, 9229]
        );
    }

    #[test]
    fn netstat_keeps_only_listening_rows() {
        let out = "\nActive Connections\n\n  Proto  Local Address          Foreign Address        State           PID\n  TCP    0.0.0.0:135            0.0.0.0:0              LISTENING       1044\n  TCP    127.0.0.1:3000         0.0.0.0:0              LISTENING       8812\n  TCP    [::]:8080              [::]:0                 LISTENING       8812\n  TCP    127.0.0.1:50000        127.0.0.1:3000         ESTABLISHED     9000\n  TCP    0.0.0.0:445            0.0.0.0:0              LISTENING       0\n";
        let found = parse_netstat(out);
        assert_eq!(
            found[&8812].iter().copied().collect::<Vec<_>>(),
            vec![3000, 8080]
        );
        assert!(!found.contains_key(&9000));
        assert!(!found.contains_key(&0));
    }

    #[test]
    fn proc_net_tcp_listening_rows_by_inode() {
        let table = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n   0: 00000000:0BB8 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 41234 1 0000000000000000 100 0 0 10 0\n   1: 0100007F:1F90 0100007F:D431 01 00000000:00000000 00:00000000 00000000  1000        0 41235 1 0000000000000000 20 4 30 10 -1\n";
        let found = parse_proc_net_tcp(table);
        assert_eq!(found.get(&41234), Some(&3000));
        assert_eq!(found.get(&41235), None);
    }

    #[test]
    fn ports_label_caps_the_list() {
        assert_eq!(ports_label(&[]), None);
        assert_eq!(ports_label(&[3000]).as_deref(), Some(":3000"));
        assert_eq!(
            ports_label(&[3000, 5173, 8080, 9229, 9230]).as_deref(),
            Some(":3000 :5173 :8080 +2")
        );
    }

    #[test]
    fn gh_json_becomes_a_status() {
        let open = r#"{"number":12,"url":"https://github.com/o/r/pull/12","state":"OPEN","isDraft":false,
            "statusCheckRollup":[{"__typename":"CheckRun","status":"COMPLETED","conclusion":"SUCCESS"},
                                 {"__typename":"StatusContext","state":"PENDING"}]}"#;
        let pr = parse_gh_pr(open).unwrap();
        assert_eq!(pr.checks, PrChecks::Pending);
        assert_eq!(pr.label(), "PR #12 checks running");

        let failing = r#"{"number":3,"url":"https://github.com/o/r/pull/3","state":"OPEN","isDraft":true,
            "statusCheckRollup":[{"status":"COMPLETED","conclusion":"FAILURE"}]}"#;
        assert_eq!(
            parse_gh_pr(failing).unwrap().label(),
            "PR #3 checks failing"
        );

        let draft = r#"{"number":4,"url":"https://github.com/o/r/pull/4","state":"OPEN","isDraft":true,"statusCheckRollup":[]}"#;
        assert_eq!(parse_gh_pr(draft).unwrap().label(), "PR #4 draft");

        let merged = r#"{"number":5,"url":"https://github.com/o/r/pull/5","state":"MERGED","isDraft":false,
            "statusCheckRollup":[{"status":"COMPLETED","conclusion":"FAILURE"}]}"#;
        assert_eq!(parse_gh_pr(merged).unwrap().label(), "PR #5 merged");
    }

    #[test]
    fn gh_output_that_is_not_a_pr_is_none() {
        assert_eq!(parse_gh_pr(""), None);
        assert_eq!(parse_gh_pr("no pull requests found for branch"), None);
        // A URL that is not https is never opened.
        assert_eq!(
            parse_gh_pr(r#"{"number":1,"url":"file:///etc/passwd","state":"OPEN"}"#),
            None
        );
    }
}
