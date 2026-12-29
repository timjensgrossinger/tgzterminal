//! Launching an agent on a branch of its own, in a new `git worktree`, and
//! removing that worktree again.
//!
//! Both run as a short POSIX script *inside the pane's own shell*, not from
//! this process: that is the one place that sees the repository the way the
//! agent will -- a WSL distro's Linux paths, an SSH host's filesystem -- and
//! it keeps every `git` call off the GUI thread. Branch, folder and the agent's
//! argv travel as positional parameters and are never re-parsed as shell.

use super::wsl_paths;
use std::path::{Path, PathBuf};

/// `$0` of the launch script, which is what `ps` shows for it.
const LAUNCH_ARG0: &str = "tgz-worktree";
/// `$0` of the remove script.
const REMOVE_ARG0: &str = "tgz-worktree-remove";

/// Creates the worktree from the pane's directory, then becomes the agent.
///
/// `$1` the branch, `$2` the configured root ("" for beside the repository),
/// the rest the agent's argv. A failure stays on screen until Enter, so the
/// pane does not vanish with the reason in it.
const LAUNCH_SCRIPT: &str = r#"branch=$1; root=$2; shift 2
fail() { printf '\n%s\n' "$*" >&2; printf 'Press Enter to close.'; read -r _; exit 1; }
top=$(git rev-parse --show-toplevel 2>/dev/null) || fail "Not inside a git repository: $(pwd)"
name=${top##*/}
case $root in
  "") base="${top%/*}/$name.worktrees" ;;
  "~") base="$HOME/$name" ;;
  "~/"*) base="$HOME/${root#"~/"}/$name" ;;
  *) base="$root/$name" ;;
esac
dir="$base/$(printf '%s' "$branch" | tr '/' '-')"
mkdir -p "$base" || fail "Cannot create $base"
git -C "$top" worktree add -b "$branch" "$dir" >&2 || fail "git worktree add failed."
cd "$dir" || fail "Cannot enter $dir"
printf 'Worktree %s on branch %s\n' "$dir" "$branch" >&2
exec "$@""#;

/// Removes the linked worktree the pane's directory is in, then deletes its
/// branch only when that branch is merged (`git branch -d`). `git worktree
/// remove` itself refuses a worktree with uncommitted changes.
const REMOVE_SCRIPT: &str = r#"fail() { printf '\n%s\n' "$*" >&2; printf 'Press Enter to close.'; read -r _; exit 1; }
top=$(git rev-parse --show-toplevel 2>/dev/null) || fail "Not inside a git repository: $(pwd)"
gitdir=$(cd "$(git rev-parse --git-dir)" && pwd -P)
common=$(cd "$(git rev-parse --git-common-dir)" && pwd -P)
[ "$gitdir" != "$common" ] || fail "$top is the main checkout, not a worktree. Nothing removed."
branch=$(git branch --show-current)
cd "$common" || fail "Cannot reach $common"
if git --git-dir="$common" worktree remove "$top"; then
  printf 'Removed %s\n' "$top"
  if [ -n "$branch" ]; then
    if git --git-dir="$common" branch -d "$branch" >/dev/null 2>&1; then
      printf 'Deleted branch %s: it was merged.\n' "$branch"
    else
      printf 'Kept branch %s: it has commits that are not merged yet.\n' "$branch"
    fi
  fi
else
  printf '\nNothing removed. Commit or stash the changes first, or run:\n  git worktree remove --force %s\n' "$top"
fi
printf 'Press Enter to close.'; read -r _"#;

/// The branch for a new worktree: `<prefix><adapter>-<YYYYMMDD-HHMMSS>`.
///
/// The prefix comes from config and the adapter id from the launcher, so both
/// are cut down to characters that are safe in a ref; a prefix that is left
/// unusable falls back to `agent/`.
pub fn branch_name(prefix: &str, adapter_id: &str, stamp: &str) -> String {
    let clean = |text: &str| -> String {
        text.chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/'))
            .collect()
    };
    let mut prefix = clean(prefix);
    if !prefix.is_empty() && !prefix.ends_with(['/', '-', '_']) {
        prefix.push('/');
    }
    let adapter = clean(adapter_id).replace('/', "-");
    let adapter = if adapter.is_empty() {
        "agent"
    } else {
        &adapter
    };
    let candidate = format!("{prefix}{adapter}-{stamp}");
    if is_safe_branch_name(&candidate) {
        candidate
    } else {
        format!("agent/{adapter}-{stamp}")
    }
}

/// The current local time as the branch name's stamp.
pub fn branch_stamp_now() -> String {
    chrono::Local::now().format("%Y%m%d-%H%M%S").to_string()
}

/// A conservative subset of `git check-ref-format --branch`: no leading `-`
/// (it would read as an option), no `..`, no empty or dot-led component, no
/// `.lock` suffix, and only `[A-Za-z0-9._/-]`.
pub fn is_safe_branch_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 200
        && !name.starts_with('-')
        && !name.contains("..")
        && !name.ends_with(".lock")
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/'))
        && name
            .split('/')
            .all(|part| !part.is_empty() && !part.starts_with('.'))
}

/// `argv` changed to create a worktree first and run the agent inside it.
///
/// The script has to run where the agent runs: inside the login-shell wrapper
/// of a WSL launch (so the distro's `git` and `PATH` apply), else in front of
/// the whole command. `None` when the target is a Windows shell, which has no
/// POSIX `sh` to run it with.
pub fn launch_argv(
    argv: &[String],
    branch: &str,
    root: Option<&str>,
    target_is_posix: bool,
) -> Option<Vec<String>> {
    if argv.is_empty() || !is_safe_branch_name(branch) {
        return None;
    }
    let prefix = vec![
        "sh".to_string(),
        "-c".to_string(),
        LAUNCH_SCRIPT.to_string(),
        LAUNCH_ARG0.to_string(),
        branch.to_string(),
        root.unwrap_or("").to_string(),
    ];
    let at = if let Some(i) = wsl_paths::login_wrap_command_start(argv) {
        i
    } else if wsl_paths::wsl_exec_distro(argv).is_some() {
        // `wsl.exe -d <distro> --exec <command…>`
        4
    } else if target_is_posix {
        0
    } else {
        return None;
    };
    let mut out = argv.to_vec();
    out.splice(at..at, prefix);
    Some(out)
}

/// The argv that removes the worktree a pane's directory is in.
pub fn remove_argv() -> Vec<String> {
    vec![
        "sh".to_string(),
        "-c".to_string(),
        REMOVE_SCRIPT.to_string(),
        REMOVE_ARG0.to_string(),
    ]
}

/// The top folder of the *linked* worktree `dir` is in, or `None` for the
/// main checkout or no git at all.
///
/// A linked worktree's `.git` is a file pointing into the main repository's
/// `.git/worktrees/<name>`; the main checkout's is a directory. Reads two
/// small files at most per level, so it is cheap on a local disk; callers
/// probe network paths off the paint path.
pub fn linked_worktree_top(dir: &Path) -> Option<PathBuf> {
    let mut dir = dir;
    loop {
        let git = dir.join(".git");
        if git.is_dir() {
            return None;
        }
        if git.is_file() {
            let pointer = std::fs::read_to_string(&git).ok()?;
            let target = pointer.strip_prefix("gitdir:")?.trim().replace('\\', "/");
            // `…/.git/modules/<name>` is a submodule, not a worktree.
            return target.contains("/worktrees/").then(|| dir.to_path_buf());
        }
        dir = dir.parent()?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn branch_names_are_prefixed_and_stamped() {
        assert_eq!(
            branch_name("agent/", "claude", "20261229-101500"),
            "agent/claude-20261229-101500"
        );
        // A prefix without a separator gets one.
        assert_eq!(branch_name("wip", "codex", "1"), "wip/codex-1");
        assert_eq!(branch_name("", "codex", "1"), "codex-1");
    }

    #[test]
    fn hostile_prefixes_fall_back_or_are_cleaned() {
        assert_eq!(branch_name("--force ", "claude", "1"), "agent/claude-1");
        assert_eq!(branch_name("a b;rm -rf", "claude", "1"), "abrm-rf/claude-1");
        assert_eq!(branch_name("../x/", "claude", "1"), "agent/claude-1");
        assert_eq!(
            branch_name("agent/", "my/adapter", "1"),
            "agent/my-adapter-1"
        );
    }

    #[test]
    fn unsafe_branch_names_are_refused() {
        for bad in [
            "", "-x", "a..b", "a/.b", "a//b", "a/", "x.lock", "a b", "a~1", "a:b",
        ] {
            assert!(!is_safe_branch_name(bad), "{:?} should be refused", bad);
        }
        assert!(is_safe_branch_name("agent/claude-20261229-101500"));
    }

    #[test]
    fn host_launch_runs_the_script_in_front_of_the_agent() {
        let argv = launch_argv(&strings(&["claude"]), "agent/claude-1", None, true).unwrap();
        assert_eq!(argv[0], "sh");
        assert_eq!(argv[1], "-c");
        assert_eq!(
            &argv[3..],
            &strings(&[LAUNCH_ARG0, "agent/claude-1", "", "claude"])
        );
    }

    #[test]
    fn wsl_launch_runs_the_script_inside_the_login_shell() {
        let wrapped = wsl_paths::launch_wrap(strings(&["claude", "--model", "x"]));
        let argv = launch_argv(&wrapped, "agent/claude-1", Some("~/wt"), false).unwrap();
        // The login wrapper stays first, so the distro's PATH applies to git.
        assert_eq!(&argv[..3], &wrapped[..3]);
        assert_eq!(argv[3], "sh");
        assert_eq!(
            &argv[6..],
            &strings(&[
                LAUNCH_ARG0,
                "agent/claude-1",
                "~/wt",
                "claude",
                "--model",
                "x"
            ])
        );
    }

    #[test]
    fn wsl_exec_launch_runs_the_script_after_exec() {
        let argv = wsl_paths::wsl_exec_argv("Ubuntu", wsl_paths::launch_wrap(strings(&["claude"])));
        let out = launch_argv(&argv, "agent/claude-1", None, false).unwrap();
        assert_eq!(&out[..4], &argv[..4]);
        assert_eq!(out.last().map(String::as_str), Some("claude"));
        assert!(out.iter().any(|a| a == LAUNCH_SCRIPT));
    }

    #[test]
    fn a_windows_shell_target_is_refused() {
        assert!(launch_argv(&strings(&["claude.cmd"]), "agent/claude-1", None, false).is_none());
        assert!(launch_argv(&strings(&["claude"]), "-bad", None, true).is_none());
    }

    #[test]
    fn linked_worktrees_are_told_from_main_checkouts_and_submodules() {
        let temp = tempfile::tempdir().unwrap();
        let main = temp.path().join("main");
        std::fs::create_dir_all(main.join(".git")).unwrap();
        std::fs::create_dir_all(main.join("src")).unwrap();
        assert_eq!(linked_worktree_top(&main.join("src")), None);

        let linked = temp.path().join("linked");
        std::fs::create_dir_all(linked.join("deep/er")).unwrap();
        std::fs::write(
            linked.join(".git"),
            "gitdir: /repo/main/.git/worktrees/linked\n",
        )
        .unwrap();
        assert_eq!(linked_worktree_top(&linked.join("deep/er")), Some(linked));

        let sub = temp.path().join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(sub.join(".git"), "gitdir: ../main/.git/modules/sub\n").unwrap();
        assert_eq!(linked_worktree_top(&sub), None);
    }
}
