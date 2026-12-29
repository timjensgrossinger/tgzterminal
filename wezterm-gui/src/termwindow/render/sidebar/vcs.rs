//! Which git or SVN branch a directory is on, and the project root above
//! it, with paths on network shares probed off the GUI thread.

use super::*;

/// What the nearest version-control marker above a directory says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum VcsHead {
    /// A git checkout: the branch (or short commit when detached).
    Git(String),
    /// A Subversion working copy root; its branch is read from `.svn/wc.db`,
    /// which is SQLite and so is read off the paint path.
    Svn(PathBuf),
}

/// Walk up from `dir` to the nearest `.git` or `.svn` -- whichever is closer,
/// the same rule as the Changes panel's `detect_vcs`, so a git checkout inside
/// an SVN working copy (or the other way round) reports its own branch.
pub(super) fn find_vcs_head(mut dir: &Path) -> Option<VcsHead> {
    loop {
        let git = dir.join(".git");
        if git.is_dir() {
            let head = std::fs::read_to_string(git.join("HEAD")).ok()?;
            return parse_git_head(&head).map(VcsHead::Git);
        }
        if git.is_file() {
            let indirection = std::fs::read_to_string(&git).ok()?;
            let Some(git_dir) = indirection.strip_prefix("gitdir:").map(str::trim) else {
                return None;
            };
            let git_dir = if Path::new(git_dir).is_absolute() {
                PathBuf::from(git_dir)
            } else {
                dir.join(git_dir)
            };
            let head = std::fs::read_to_string(git_dir.join("HEAD")).ok()?;
            return parse_git_head(&head).map(VcsHead::Git);
        }
        if dir.join(".svn").is_dir() {
            return Some(VcsHead::Svn(dir.to_path_buf()));
        }
        dir = dir.parent()?;
    }
}

/// The branch an SVN working copy is checked out from, from its own metadata
/// (`.svn/wc.db`, SVN 1.7+), without starting `svn`. `None` for an older
/// working copy format or a database that is busy or unreadable.
///
/// Blocking file I/O: called off the GUI thread only.
pub(super) fn read_svn_branch(wc_root: &Path) -> Option<String> {
    use rusqlite::{Connection, OpenFlags};
    let db = wc_root.join(".svn").join("wc.db");
    if !db.is_file() {
        return None;
    }
    let conn = Connection::open_with_flags(
        &db,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()?;
    // `svn` holds a write lock while it works; wait a moment, then give up
    // until the next refresh rather than stall the probe thread.
    conn.busy_timeout(Duration::from_millis(200)).ok()?;
    let repos_path: String = conn
        .query_row(
            "SELECT repos_path FROM nodes \
             WHERE local_relpath = '' AND op_depth = 0 LIMIT 1",
            [],
            |row| row.get(0),
        )
        .ok()?;
    svn_branch_label(&repos_path)
}

/// Name an SVN checkout by the conventional layout of its repository path:
/// `…/branches/<name>/…` and `…/tags/<name>/…` give `<name>`, anything under
/// `trunk` gives `trunk`, and a path that follows neither gives its last
/// segment.
pub(super) fn svn_branch_label(repos_path: &str) -> Option<String> {
    let parts: Vec<&str> = repos_path.split('/').filter(|p| !p.is_empty()).collect();
    for (i, part) in parts.iter().enumerate() {
        if matches!(*part, "branches" | "tags") {
            if let Some(name) = parts.get(i + 1) {
                return Some(name.to_string());
            }
        }
        if *part == "trunk" {
            return Some("trunk".to_string());
        }
    }
    parts.last().map(|last| last.to_string())
}

/// Results of filesystem walks over network (UNC) paths, computed off the
/// GUI thread.
///
/// A WSL pane's cwd arrives as `\\wsl.localhost\<distro>\...` or, from a
/// shell's OSC 7 `file://<host>/...`, as `\\<host>\...` -- an SMB lookup of
/// this very machine. The sidebar walks those up to the root looking for
/// `.git` and project markers every frame, and each miss on such a path can
/// block for seconds: the "random freezes" with a WSL pane open. Local paths
/// are still walked inline; they are cheap and callers rely on the answer
/// being current.
pub(super) struct NetworkPathProbes<T> {
    entries: HashMap<PathBuf, (Instant, Option<T>)>,
    in_flight: HashSet<PathBuf>,
}

impl<T> Default for NetworkPathProbes<T> {
    fn default() -> Self {
        Self {
            entries: HashMap::new(),
            in_flight: HashSet::new(),
        }
    }
}

/// How long a network-path walk result is reused before it is redone.
pub(super) const NETWORK_PATH_PROBE_TTL: Duration = Duration::from_secs(10);

pub(super) fn is_network_path(path: &Path) -> bool {
    let text = path.as_os_str().to_string_lossy();
    text.starts_with(r"\\") || text.starts_with("//")
}

/// `probe(path)`, inline for a local path; for a network path the last
/// result (or `None`), with a background refresh started when it is stale.
pub(super) fn probe_path_off_thread<T: Clone + Send + 'static>(
    cache: &'static LazyLock<Mutex<NetworkPathProbes<T>>>,
    path: &Path,
    probe: fn(&Path) -> Option<T>,
) -> Option<T> {
    if !is_network_path(path) {
        return probe(path);
    }
    probe_cached_off_thread(cache, path, probe)
}

/// The last result of `probe(path)` (or `None`), with a background refresh
/// started when it is older than [`NETWORK_PATH_PROBE_TTL`]. For probes too
/// slow for paint on any path, such as opening a database.
pub(super) fn probe_cached_off_thread<T: Clone + Send + 'static>(
    cache: &'static LazyLock<Mutex<NetworkPathProbes<T>>>,
    path: &Path,
    probe: fn(&Path) -> Option<T>,
) -> Option<T> {
    let now = Instant::now();
    let mut probes = cache.lock().unwrap();
    let cached = probes.entries.get(path).cloned();
    let fresh = cached
        .as_ref()
        .is_some_and(|(at, _)| now.duration_since(*at) < NETWORK_PATH_PROBE_TTL);
    if !fresh && !probes.in_flight.contains(path) {
        if probes.entries.len() > 128 {
            probes.entries.clear();
        }
        probes.in_flight.insert(path.to_path_buf());
        let owned = path.to_path_buf();
        let spawned = std::thread::Builder::new()
            .name("sidebar-path-probe".into())
            .spawn(move || {
                let answer = probe(&owned);
                let mut probes = cache.lock().unwrap();
                probes.in_flight.remove(&owned);
                probes.entries.insert(owned, (Instant::now(), answer));
            });
        if spawned.is_err() {
            probes.in_flight.remove(path);
        }
    }
    cached.and_then(|(_, answer)| answer)
}

pub(super) static VCS_HEAD_PROBES: LazyLock<Mutex<NetworkPathProbes<VcsHead>>> =
    LazyLock::new(Default::default);
pub(super) static SVN_BRANCH_PROBES: LazyLock<Mutex<NetworkPathProbes<String>>> =
    LazyLock::new(Default::default);
pub(super) static WORKTREE_TOP_PROBES: LazyLock<Mutex<NetworkPathProbes<PathBuf>>> =
    LazyLock::new(Default::default);
pub(super) static PROJECT_ROOT_PROBES: LazyLock<Mutex<NetworkPathProbes<PathBuf>>> =
    LazyLock::new(Default::default);

/// The git or SVN branch `dir` is in ([`find_vcs_head`]), never blocking
/// paint: a network path is walked off-thread, and an SVN working copy's
/// database is always read off-thread (the first frames show no branch).
pub(super) fn vcs_branch_for(dir: &Path) -> Option<String> {
    match probe_path_off_thread(&VCS_HEAD_PROBES, dir, find_vcs_head)? {
        VcsHead::Git(branch) => Some(branch),
        VcsHead::Svn(root) => probe_cached_off_thread(&SVN_BRANCH_PROBES, &root, read_svn_branch),
    }
}

/// [`crate::agent_herd::project_root_for`], never blocking paint on a
/// network path.
pub(super) fn project_root_off_thread(dir: &Path) -> Option<PathBuf> {
    probe_path_off_thread(
        &PROJECT_ROOT_PROBES,
        dir,
        crate::agent_herd::project_root_for,
    )
}

pub(super) fn parse_git_head(head: &str) -> Option<String> {
    let head = head.trim();
    head.strip_prefix("ref: refs/heads/")
        .map(|branch| branch.to_string())
        .or_else(|| {
            if head.is_empty() {
                None
            } else {
                Some(head.chars().take(8).collect())
            }
        })
}
