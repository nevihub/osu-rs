#!/bin/bash
# Builds the release game and copies it over the exe the desktop shortcut runs (osu-rs.exe in the repo root).
# Usage (from the repo root):  bash tools/install-local.sh
# The build is named osu-app.exe; the shortcut's copy is osu-rs.exe. While the game is open the copy is refused, so close it first.
set -euo pipefail
ROOT="$(git rev-parse --show-toplevel)"
cd "$ROOT"
TARGET="${CARGO_TARGET_DIR:-V:/cargo-target/osu-rs}"
CARGO_TARGET_DIR="$TARGET" cargo build -q --release -p osu-app
if tasklist //FI "IMAGENAME eq osu-rs.exe" //NH 2>/dev/null | grep -qi "^osu-rs.exe"; then
  echo "osu-rs.exe is running: close the game, then run this again (the build is done, so it only copies)"; exit 1
fi
cp "$TARGET/release/osu-app.exe" osu-rs.exe
echo "osu-rs.exe updated: $(date -r osu-rs.exe '+%I:%M %p'), $(git log -1 --format='%h %s' | cut -c1-80)"
