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

running() { tasklist //FI "IMAGENAME eq $1" //NH 2>/dev/null | grep -qi "^$1"; }

case "${1:-}" in
  --rollback)
    [ -f osu-rs.prev.exe ] || { echo "no osu-rs.prev.exe to roll back to"; exit 1; }
    running osu-rs.exe && { echo "osu-rs.exe is running: close the game first"; exit 1; }
    mv -f osu-rs.exe osu-rs.bad.exe && cp osu-rs.prev.exe osu-rs.exe
    echo "rolled back: osu-rs.exe is the previous build again (the replaced one is osu-rs.bad.exe)"; exit 0 ;;
  --try)
    WT="${2:?usage: install-local.sh --try <worktree path>}"
    TRY_TARGET="$(osu_rs_build_dir osu-rs-orch)"
    (cd "$WT" && CARGO_TARGET_DIR="$TRY_TARGET" cargo build -q --release -p osu-app)
    running osu-rs-try.exe && { echo "osu-rs-try.exe is running: close it first"; exit 1; }
    cp "$TRY_TARGET/release/osu-app.exe" osu-rs-try.exe
    echo "osu-rs-try.exe built from $WT ($(git -C "$WT" log -1 --format='%h' 2>/dev/null) + uncommitted work): run it, osu-rs.exe is unchanged"; exit 0 ;;
esac

CARGO_TARGET_DIR="$TARGET" cargo build -q --release -p osu-app
if running osu-rs.exe; then
  echo "osu-rs.exe is running: close the game, then run this again (the build is done, so it only copies)"; exit 1
fi
[ -f osu-rs.exe ] && cp -f osu-rs.exe osu-rs.prev.exe
cp "$TARGET/release/osu-app.exe" osu-rs.exe
echo "osu-rs.exe updated: $(date -r osu-rs.exe '+%I:%M %p'), $(git log -1 --format='%h %s' | cut -c1-80) (old one kept as osu-rs.prev.exe; undo: --rollback)"
