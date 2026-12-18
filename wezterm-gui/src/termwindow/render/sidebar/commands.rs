//! Finding installed commands: PATH and PATHEXT lookup, the fallback
//! install folders, Git for Windows' bash, and npm `.cmd` shims.

use super::*;

#[cfg(unix)]
pub(super) fn path_is_executable(path: &Path) -> bool {
    fs::metadata(path)
        .map(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
pub(super) fn path_is_executable(path: &Path) -> bool {
    fs::metadata(path)
        .map(|metadata| metadata.is_file())
        .unwrap_or(false)
}

/// Directories probed after `$PATH` when resolving an agent command.
///
/// A GUI app launched from Finder/Dock inherits launchd's minimal PATH
/// (`/usr/bin:/bin:/usr/sbin:/sbin`), not the login shell's, so an agent
/// installed under the user's home — Claude Code lands in `~/.local/bin` — is
/// invisible to a plain PATH probe and its launcher button never appears.
pub(super) fn fallback_command_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    // `HOME` is normally unset on Windows; `USERPROFILE` is the same place.
    let home = env::var_os("HOME").or_else(|| {
        if cfg!(windows) {
            env::var_os("USERPROFILE")
        } else {
            None
        }
    });
    if cfg!(windows) {
        // npm's global bin on Windows, where `npm i -g` puts `claude.cmd`.
        if let Some(appdata) = env::var_os("APPDATA") {
            dirs.push(PathBuf::from(appdata).join("npm"));
        }
    }
    if let Some(home) = home.map(PathBuf::from) {
        for rel in [
            ".local/bin",
            "bin",
            ".claude/local",
            ".bun/bin",
            ".cargo/bin",
            ".volta/bin",
            ".npm-global/bin",
            ".yarn/bin",
        ] {
            dirs.push(home.join(rel));
        }
    }
    if !cfg!(windows) {
        // On Windows these are relative to the current drive's root, which
        // for a process started from a network share is a network lookup.
        dirs.push(PathBuf::from("/opt/homebrew/bin"));
        dirs.push(PathBuf::from("/usr/local/bin"));
    }
    dirs
}

/// How long a [`resolve_command_path`] answer is reused.
///
/// Resolving is a `metadata` call per PATH entry -- per `PATHEXT` extension on
/// Windows, roughly 600 of them for one miss -- and agent-pane detection asks
/// again for every adapter each time a pane's screen changes. A new install
/// shows up within this long.
pub(super) const COMMAND_RESOLVE_TTL: Duration = Duration::from_secs(30);

pub(super) static COMMAND_RESOLVE_CACHE: LazyLock<
    Mutex<HashMap<String, (Instant, Option<PathBuf>)>>,
> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// Absolute path of an installed command, or `None` when it is not installed.
///
/// Callers spawn the resolved path rather than the bare name: the child
/// inherits this process's PATH, so a name found only through
/// `fallback_command_dirs` would fail to exec.
pub(super) fn resolve_command_path(command: &str) -> Option<PathBuf> {
    let command = command.trim();
    if command.is_empty() {
        return None;
    }
    let now = Instant::now();
    if let Some((resolved_at, answer)) = COMMAND_RESOLVE_CACHE.lock().unwrap().get(command) {
        if now.duration_since(*resolved_at) < COMMAND_RESOLVE_TTL {
            return answer.clone();
        }
    }
    let answer = resolve_command_path_uncached(command);
    let mut cache = COMMAND_RESOLVE_CACHE.lock().unwrap();
    // Keys are adapter and shell program names, a handful; the bound only
    // guards against a config that templates the program itself.
    if cache.len() > 256 {
        cache.clear();
    }
    cache.insert(command.to_string(), (now, answer.clone()));
    answer
}

pub(super) fn resolve_command_path_uncached(command: &str) -> Option<PathBuf> {
    let extensions = if cfg!(windows) {
        Some(pathext_list(env::var("PATHEXT").ok().as_deref()))
    } else {
        None
    };
    let command_path = Path::new(command);
    if command_path.components().count() > 1 {
        return command_candidates(command_path, extensions.as_deref())
            .into_iter()
            .find(|candidate| path_is_executable(candidate));
    }
    let path_dirs: Vec<PathBuf> = env::var_os("PATH")
        .map(|path| env::split_paths(&path).collect())
        .unwrap_or_default();
    path_dirs
        .into_iter()
        .chain(fallback_command_dirs())
        .flat_map(|dir| command_candidates(&dir.join(command), extensions.as_deref()))
        .find(|candidate| path_is_executable(candidate))
}

/// Git for Windows' `bash.exe`, or `None`.
///
/// Git Bash is not on PATH in a default install, so the standard install
/// roots (machine-wide and per-user) are probed first, then the `bin`
/// directory next to whatever `git.exe` is on PATH.
pub(crate) fn find_git_bash() -> Option<PathBuf> {
    let roots = ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"]
        .iter()
        .filter_map(|var| env::var_os(var).map(|root| PathBuf::from(root).join("Git")))
        .chain(
            env::var_os("LOCALAPPDATA")
                .map(|root| PathBuf::from(root).join("Programs").join("Git")),
        )
        .chain(
            // `<root>\cmd\git.exe` is what the installer puts on PATH.
            resolve_command_path("git").and_then(|git| Some(git.parent()?.parent()?.to_path_buf())),
        );
    roots
        .map(|root| root.join("bin").join("bash.exe"))
        .find(|bash| path_is_executable(bash))
}

/// Executable extensions from `PATHEXT`, lowercased, with Windows' own
/// default when the variable is unset or empty.
pub(super) fn pathext_list(raw: Option<&str>) -> Vec<String> {
    let parsed: Vec<String> = raw
        .unwrap_or_default()
        .split(';')
        .map(|ext| ext.trim().to_ascii_lowercase())
        .filter(|ext| ext.starts_with('.') && ext.len() > 1)
        .collect();
    if parsed.is_empty() {
        [".com", ".exe", ".bat", ".cmd"]
            .iter()
            .map(|ext| ext.to_string())
            .collect()
    } else {
        parsed
    }
}

/// Paths `path` may be installed as. `extensions` is `Some` on Windows only.
///
/// On Windows a bare `claude` is `claude.exe` or npm's `claude.cmd`; the
/// extensionless file npm drops next to them is a POSIX shell script that
/// Windows cannot execute, so a name without an extension only ever matches
/// through `PATHEXT`. A name that already has one (`pwsh.exe`) is taken as is.
pub(super) fn command_candidates(path: &Path, extensions: Option<&[String]>) -> Vec<PathBuf> {
    match extensions {
        Some(extensions) if path.extension().is_none() => extensions
            .iter()
            .map(|ext| {
                let mut candidate = path.as_os_str().to_os_string();
                candidate.push(ext);
                PathBuf::from(candidate)
            })
            .collect(),
        _ => vec![path.to_path_buf()],
    }
}

/// `argv` with its program replaced by the resolved path, in a form a pty
/// can spawn, or `None` when it cannot be started safely.
///
/// `CreateProcessW` cannot start a batch file on its own, and npm installs
/// agent CLIs on Windows as `.cmd` shims. Those are started as the `node`
/// script they wrap wherever the shim can be read (see [`npm_shim_target`]),
/// because `cmd.exe /c` re-parses its command line: `&`, `|` or `%` in an
/// argument (a session title, a `{cwd}` such as `C:\R&D`) would run as
/// commands, and two quoted items (a path with a space plus an argument with
/// one) have their quotes stripped. Only a batch file that is not a
/// recognisable shim still goes through `cmd.exe`, and only when its command
/// line is one cmd reads back unchanged.
pub(super) fn spawnable_argv(resolved: &Path, mut argv: Vec<String>) -> Option<Vec<String>> {
    let program = resolved.to_string_lossy().into_owned();
    let is_batch = resolved
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("cmd") || ext.eq_ignore_ascii_case("bat"));
    if argv.is_empty() {
        argv.push(program);
    } else {
        argv[0] = program;
    }
    if !is_batch {
        return Some(argv);
    }
    if let Some((node, script)) = cached_npm_shim_target(resolved) {
        let mut direct = vec![
            node.to_string_lossy().into_owned(),
            script.to_string_lossy().into_owned(),
        ];
        direct.extend(argv.into_iter().skip(1));
        return Some(direct);
    }
    if !cmd_reads_back_unchanged(&argv) {
        log::warn!(
            "not starting {} through cmd.exe: its arguments contain characters \
             cmd.exe would reinterpret",
            argv[0]
        );
        return None;
    }
    let mut wrapped = vec!["cmd.exe".to_string(), "/d".to_string(), "/c".to_string()];
    wrapped.extend(argv);
    Some(wrapped)
}

/// Whether `cmd.exe /d /c <argv>` runs exactly `argv`, given that the pty
/// quotes an element only when it contains whitespace or a quote.
pub(super) fn cmd_reads_back_unchanged(argv: &[String]) -> bool {
    const CMD_SPECIAL: &[char] = &['&', '|', '<', '>', '^', '%', '!', '"', '(', ')', '\n', '\r'];
    if argv.iter().any(|arg| arg.contains(CMD_SPECIAL)) {
        return false;
    }
    // More than one quoted element and cmd strips the first and the last
    // quote of the whole line, splicing the two together.
    argv.iter()
        .filter(|arg| arg.is_empty() || arg.contains(char::is_whitespace))
        .count()
        <= 1
}

pub(super) static NPM_SHIM_CACHE: LazyLock<
    Mutex<HashMap<PathBuf, (Instant, Option<(PathBuf, PathBuf)>)>>,
> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// [`npm_shim_target`], remembered for [`COMMAND_RESOLVE_TTL`]: spawnable
/// argv is rebuilt whenever agent detection asks what a pane can do.
pub(super) fn cached_npm_shim_target(shim: &Path) -> Option<(PathBuf, PathBuf)> {
    let now = Instant::now();
    if let Some((read_at, target)) = NPM_SHIM_CACHE.lock().unwrap().get(shim) {
        if now.duration_since(*read_at) < COMMAND_RESOLVE_TTL {
            return target.clone();
        }
    }
    let target = npm_shim_target(shim);
    let mut cache = NPM_SHIM_CACHE.lock().unwrap();
    if cache.len() > 64 {
        cache.clear();
    }
    cache.insert(shim.to_path_buf(), (now, target.clone()));
    target
}

/// The `node` and script an npm (or pnpm) `.cmd` shim runs, or `None` when
/// `shim` is not one or its target is missing.
///
/// Mirrors the shim itself: the `node.exe` next to it when there is one,
/// otherwise the `node` on PATH.
pub(super) fn npm_shim_target(shim: &Path) -> Option<(PathBuf, PathBuf)> {
    let dir = shim.parent()?;
    // A shim is a few hundred bytes; anything large is not one.
    if fs::metadata(shim).ok()?.len() > 16 * 1024 {
        return None;
    }
    let text = fs::read_to_string(shim).ok()?;
    let relative = npm_shim_script(&text)?;
    let script = relative
        .split(['\\', '/'])
        .filter(|part| !part.is_empty())
        .fold(dir.to_path_buf(), |path, part| path.join(part));
    if !script.is_file() {
        return None;
    }
    let bundled_node = dir.join("node.exe");
    let node = if bundled_node.is_file() {
        bundled_node
    } else {
        resolve_command_path("node")?
    };
    Some((node, script))
}

/// The script path, relative to the shim's directory, that a `.cmd` shim
/// hands to node.
///
/// npm's shims (cmd-shim) name it as `"%dp0%\<path>"`, pnpm's as
/// `"%~dp0\<path>"`; the last such quoted path ending in a JavaScript
/// extension is the one run with the user's arguments.
pub(super) fn npm_shim_script(text: &str) -> Option<String> {
    const SCRIPT_EXTENSIONS: [&str; 3] = [".js", ".cjs", ".mjs"];
    let mut found = None;
    for marker in ["\"%dp0%\\", "\"%~dp0\\"] {
        let mut rest = text;
        while let Some(start) = rest.find(marker) {
            let after = &rest[start + marker.len()..];
            let Some(end) = after.find('"') else {
                break;
            };
            let candidate = &after[..end];
            if SCRIPT_EXTENSIONS
                .iter()
                .any(|ext| candidate.to_ascii_lowercase().ends_with(ext))
                && !candidate.contains(['%', '\n', '\r'])
            {
                found = Some(candidate.to_string());
            }
            rest = &after[end..];
        }
    }
    found
}

#[allow(dead_code)]
pub(super) fn command_exists_on_path(command: &str) -> bool {
    resolve_command_path(command).is_some()
}
