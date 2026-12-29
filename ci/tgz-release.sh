#!/usr/bin/env bash
# Cut a TGZTerminal release only from a commit that has already built.
#
#   ci/tgz-release.sh 2026.12.3            # or tgz-v2026.12.3
#   ci/tgz-release.sh 2026.12.3 --dry-run  # everything except pushing the tag
#
# 1. Refuses unless you are on main, the tree is clean, HEAD is origin/main
#    and the tag is new.
# 2. Starts the macOS, Windows and Debian release workflows by hand on main.
#    Manual runs build and smoke-test everything and publish nothing.
# 3. Waits for all three. Any failure stops here, before a tag exists:
#    tgz-v2026.12.1 was tagged before its Windows fix and shipped without a
#    Windows build.
# 4. Pushes the tag, waits for the tag runs, then checks the release carries
#    the dmg, the Windows installer and zip, and the deb.
#
# Needs git and an authenticated gh.
set -euo pipefail

usage() {
  echo "usage: $0 <YYYY.MM.PATCH | tgz-vYYYY.MM.PATCH> [--dry-run]" >&2
  exit 2
}

[[ $# -ge 1 ]] || usage
version=${1#tgz-v}
dry_run=0
case ${2:-} in
  "") ;;
  --dry-run) dry_run=1 ;;
  *) usage ;;
esac
[[ $# -le 2 ]] || usage
[[ $version =~ ^[0-9]{4}\.[0-9]{2}\.[0-9]+$ ]] || {
  echo "error: version must look like 2026.12.3, got '$1'" >&2
  exit 2
}
tag="tgz-v$version"
workflows=(tgzterminal-release.yml tgzterminal-windows-release.yml tgzterminal-debian-release.yml)

die() {
  echo "error: $*" >&2
  exit 1
}

command -v gh >/dev/null || die "gh is not on PATH"
gh auth status >/dev/null 2>&1 || die "gh is not logged in (gh auth login)"

# --- 1. preconditions -------------------------------------------------------
[[ $(git rev-parse --abbrev-ref HEAD) == main ]] || die "not on main"
[[ -z $(git status --porcelain) ]] || die "working tree is not clean"
git fetch --quiet origin main --tags
head=$(git rev-parse HEAD)
[[ $head == "$(git rev-parse origin/main)" ]] || die "HEAD is not origin/main; push or pull first"
if git rev-parse -q --verify "refs/tags/$tag" >/dev/null; then
  die "tag $tag already exists"
fi

echo "==> Releasing $tag from ${head:0:10}"

# The newest run of $1 for $head with event $2, created at or after $3.
run_for() {
  gh run list --workflow "$1" --event "$2" --limit 20 \
    --json databaseId,headSha,createdAt \
    --jq "[.[] | select(.headSha == \"$head\" and .createdAt >= \"$3\")][0].databaseId // empty"
}

# Wait until each workflow in "${workflows[@]}" has a run for $head with event
# $1 (created at or after $2), then watch them all to the end.
watch_runs() {
  local event=$1 since=$2 ids=() id workflow tries
  for workflow in "${workflows[@]}"; do
    id=""
    for tries in $(seq 1 30); do
      id=$(run_for "$workflow" "$event" "$since")
      [[ -n $id ]] && break
      sleep 5
    done
    [[ -n $id ]] || die "no $event run of $workflow showed up for ${head:0:10}"
    echo "    $workflow: run $id"
    ids+=("$id")
  done
  local failed=0
  for id in "${ids[@]}"; do
    if ! gh run watch "$id" --exit-status --interval 30 >/dev/null; then
      echo "    run $id failed: gh run view $id --log-failed" >&2
      failed=1
    fi
  done
  return "$failed"
}

# --- 2/3. build everything by hand first ------------------------------------
since=$(date -u +%Y-%m-%dT%H:%M:%SZ)
echo "==> Starting the release workflows by hand on main"
for workflow in "${workflows[@]}"; do
  gh workflow run "$workflow" --ref main
done
echo "==> Waiting for them (this takes a while)"
watch_runs workflow_dispatch "$since" || die "a build failed; no tag was made"
echo "==> All three built and passed their smoke tests"

if [[ $dry_run == 1 ]]; then
  echo "==> Dry run: would now push $tag"
  exit 0
fi

# --- 4. tag, then check what was published ----------------------------------
since=$(date -u +%Y-%m-%dT%H:%M:%SZ)
git tag "$tag"
git push origin "$tag"
echo "==> Pushed $tag; waiting for the release runs"
watch_runs push "$since" || echo "warning: a release run failed; checking what was published" >&2

assets=$(gh release view "$tag" --json assets --jq '.assets[].name')
missing=0
for want in "TGZTerminal.dmg" "TGZTerminal-Setup-$tag.exe" \
  "TGZTerminal-windows-portable-$tag.zip" "tgzterminal_${version}_amd64.deb"; do
  if grep -qxF "$want" <<<"$assets"; then
    echo "    ok       $want"
  else
    echo "    MISSING  $want"
    missing=1
  fi
done
[[ $missing == 0 ]] || die "$tag is missing assets; fix and cut the next patch version"
echo "==> $tag is out: $(gh release view "$tag" --json url --jq .url)"
