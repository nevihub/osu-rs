#!/bin/bash
# Captures lazer's Player (autoplay) with pixels for the HUD pixel check, with the screen background and the ruleset hidden
# (oracle option --hud-only), into reference/golden/ui/hud-only: the Argon skin on linear.osu at 1920x1080, plus the oracle's atlas log
# (ORACLE_ATLAS_LOG), which the check feeds to osu-render so pictures sit where lazer put them.
# Run from the repo root:  bash crates/osu-lazer/check/capture_hud_only.sh [<dotnet root>]
export DOTNET_ROOT="${1:-C:/Users/nevi/Documents/osu-rs/.tools/dotnet}"
O=reference/golden/ui/hud-only
mkdir -p $O
rm -f $O/atlas.jsonl
ORACLE_ATLAS_LOG=$O/atlas.jsonl tools/lazer-oracle/bin/lazer-oracle.exe ui-tree player --only-present --pixels --hud-only \
  --map reference/maps/linear.osu --skin argon --times 1000,2000,6300,6500,6700,9000,15000,30000 --size 1920x1080 -o $O/linear-argon-1080.json 2>&1 | tail -2
echo done
