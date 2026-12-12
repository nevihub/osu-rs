#!/bin/bash
# Captures lazer's Player (autoplay) with pixels for the HUD pixel check, with the screen background and the ruleset hidden
# (oracle option --hud-only), into reference/golden/ui/hud-only: the Argon skin on linear.osu at 1920x1080, plus the oracle's atlas log
# (ORACLE_ATLAS_LOG), which the check feeds to osu-render so pictures sit where lazer put them.
# Run from the repo root:  bash crates/osu-lazer/check/capture_hud_only.sh [<dotnet root>]
export DOTNET_ROOT="${1:-C:/Users/nevi/Documents/osu-rs/.tools/dotnet}"
O=reference/golden/ui/hud-only
mkdir -p $O
X=${ORACLE:-tools/lazer-oracle/bin/lazer-oracle.exe}
rm -f $O/atlas.jsonl
ORACLE_ATLAS_LOG=$O/atlas.jsonl $X ui-tree player --only-present --pixels --hud-only \
  --map reference/maps/linear.osu --skin argon --times 1000,2000,6300,6500,6700,9000,15000,30000 --size 1920x1080 -o $O/linear-argon-1080.json 2>&1 | tail -2
# the classic (file) skin: its own atlas log, the order of its pictures differs; ORACLE_HIDE_REPLAY_OVERLAY hides the
# replay overlay's scrolling message (it crosses the classic mod display, whose pixel region is compared too)
rm -f $O/atlas-classic.jsonl
ORACLE_HIDE_REPLAY_OVERLAY=1 ORACLE_ATLAS_LOG=$O/atlas-classic.jsonl $X ui-tree player --only-present --pixels --hud-only \
  --map reference/maps/linear.osu --skin classic --times 1000,2000,6300,6500,6700,9000,15000,30000 --size 1920x1080 -o $O/linear-classic-1080.json 2>&1 | tail -2
# the Triangles skin: its own atlas log
rm -f $O/atlas-triangles.jsonl
ORACLE_ATLAS_LOG=$O/atlas-triangles.jsonl $X ui-tree player --only-present --pixels --hud-only \
  --map reference/maps/linear.osu --skin triangles --times 1000,2000,6300,6500,6700,9000,15000,30000 --size 1920x1080 -o $O/linear-triangles-1080.json 2>&1 | tail -2
echo done
