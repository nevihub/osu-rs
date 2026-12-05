#!/bin/bash
# Captures lazer's Player (autoplay) around spinner_heavy.osu's break (81.6 s - 97.0 s) with pixels, with the screen background and the
# ruleset hidden (oracle option --hud-only), into reference/golden/ui/hud-only: the Argon skin at 1920x1080 and the oracle's atlas log
# (ORACLE_ATLAS_LOG). The BreakArrows (GlowIcon, BlurredIcon: buffered containers with blur) are in these frames.
# Run from the repo root:  bash crates/osu-lazer/check/capture_hud_break.sh [<dotnet root>] [<out dir>]
# ORACLE=<path> picks another build of the oracle.  Two fresh runs must give identical pictures before the files are kept (pass another <out dir> and compare).
export DOTNET_ROOT="${1:-C:/Users/nevi/Documents/osu-rs/.tools/dotnet}"
O="${2:-reference/golden/ui/hud-only}"
mkdir -p "$O"
rm -f "$O/atlas-break.jsonl"
ORACLE_ATLAS_LOG="$O/atlas-break.jsonl" "${ORACLE:-tools/lazer-oracle/bin/lazer-oracle.exe}" ui-tree player --only-present --pixels --hud-only \
  --map reference/maps/spinner_heavy.osu --skin argon --times 82200,83000,90000,96500 --size 1920x1080 -o "$O/spinner-argon-1080.json" 2>&1 | tail -2
echo done
