#!/bin/bash
# Builds the release game and copies it over the exe the desktop shortcut runs (osu-rs.exe in the repo root).
# Usage (from the repo root):
#   bash tools/install-local.sh                 # build main, keep the old exe as osu-rs.prev.exe, install the new one
#   bash tools/install-local.sh --try <worktree> # build a helper's worktree to osu-rs-try.exe; osu-rs.exe is untouched
#   bash tools/install-local.sh --rollback       # put osu-rs.prev.exe back as osu-rs.exe
# The build is named osu-app.exe; the shortcut's copy is osu-rs.exe. While the game is open the copy is refused, so close it first.
set -euo pipefail
ROOT="$(git rev-parse --show-toplevel)"
cd "$ROOT"
source "$ROOT/tools/orch/cargo-env.sh"
TARGET="$(osu_rs_build_dir osu-rs)"

# Treat an unavailable process list as unknown. Query again after staging both copies.
shopt -s nocasematch
require_closed() {
  local tasks image
  if ! tasks="$(tasklist //FI "IMAGENAME eq $exe" //NH)" || [[ -z "$tasks" || "$tasks" == ERROR:* ]]; then
    echo "could not check whether $exe is running" >&2
    exit 1
  fi
  while read -r image _; do
    if [[ "$image" == "$exe" ]]; then
      echo "$exe is running: $1" >&2
      exit 1
    fi
  done <<< "$tasks"
}

stage_copy() {
  cp "$1" "$2"
  cmp -s "$1" "$2" || { echo "staged copy does not match $1" >&2; exit 1; }
}

exe=osu-rs.exe
backup=osu-rs.prev.exe
case "${1:-}" in
  --rollback)
    src=osu-rs.prev.exe
    backup=osu-rs.bad.exe
    [[ -f "$src" ]] || { echo "no osu-rs.prev.exe to roll back to"; exit 1; }
    ;;
  --try)
    WT="${2:?usage: install-local.sh --try <worktree path>}"
    TARGET="$(osu_rs_build_dir osu-rs-orch)"
    (cd "$WT" && CARGO_TARGET_DIR="$TARGET" cargo build -q --release -p osu-app)
    src="$TARGET/release/osu-app.exe"
    exe=osu-rs-try.exe
    backup=
    ;;
  "")
    CARGO_TARGET_DIR="$TARGET" cargo build -q --release -p osu-app
    src="$TARGET/release/osu-app.exe"
    ;;
  *) echo "usage: install-local.sh [--try <worktree path> | --rollback]" >&2; exit 1 ;;
esac

command -v cmp >/dev/null || { echo "cmp is needed to verify the copy" >&2; exit 1; }
[[ -f "$src" && -s "$src" ]] || { echo "empty or missing $src" >&2; exit 1; }
[[ ! -d "$exe" && ! -d "$backup" ]] || { echo "expected an executable file, found a folder" >&2; exit 1; }
case "${1:-}" in
  --try) require_closed "close it first" ;;
  --rollback) require_closed "close the game first" ;;
  *) require_closed "close the game, then run this again (the build is done, so it only copies)" ;;
esac
if [[ -f "$exe" ]] && cmp -s "$src" "$exe"; then
  echo "$exe already matches $src (nothing to roll back or install)"
  exit 0
fi

# Same volume as the shortcut. A failed copy or a late launch leaves both originals alone.
stage="$(mktemp -d .osu-rs.new.XXXXXX)"
trap 'rm -f "$stage/new" "$stage/old"; rmdir "$stage"' EXIT
stage_copy "$src" "$stage/new"
if [[ -n "$backup" && -s "$exe" ]]; then
  stage_copy "$exe" "$stage/old"
fi
require_closed "close the game first"
mv -f "$stage/new" "$exe"
if [[ -f "$stage/old" ]] && ! mv -f "$stage/old" "$backup"; then
  trap - EXIT
  echo "Installed $exe. Could not update $backup. The verified previous copy is in $ROOT/$stage/old." >&2
  exit 1
fi

case "${1:-}" in
  --rollback) echo "rolled back: osu-rs.exe is the previous build again" ;;
  --try) echo "osu-rs-try.exe built from $WT ($(git -C "$WT" log -1 --format='%h' 2>/dev/null) plus local edits). osu-rs.exe is unchanged" ;;
  *) echo "osu-rs.exe updated: $(git log -1 --format='%h %s' | cut -c1-80)"
     if [[ -s "$backup" ]]; then echo "Undo with bash tools/install-local.sh --rollback"; fi ;;
esac
