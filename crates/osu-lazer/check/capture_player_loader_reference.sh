#!/bin/bash
# Captures the player loader with lazer's BeatmapOffsetControl showing a reference score (SessionStatics.LastLocalUserScore) into
# reference/golden/ui/player-loader/{ref,ref-offset,ref-few} (the drawable trees) and {ref-iso,ref-offset-iso} (the trees, the pixels of the
# dump root alone over black and the atlas log), for crates/osu-lazer/tests/it/player_loader_slice.rs and player_loader_pixels.rs.
# Run from the repo root after building the oracle:  cd tools/lazer-oracle && ../../.tools/dotnet/dotnet.exe build LazerOracle.csproj -c Release -o bin
#
# The score: 205 made-up timed hits (5 cycles of 41 offsets, mean +8 ms; 10 hits for ref-few: too short to use). The offset step: +3 ms at
# 900 ms, after the settings pane has slid in (before, lazer's pane is masked away and does not update).
# Times stop at 1000 ms: later frames carry the player's loading spinner, whose rotation depends on wall time. Two runs are equal except
# the "wall_ms" line (and the order of the lines of the atlas log).
set -e
export DOTNET_ROOT="${DOTNET_ROOT:-$PWD/.tools/dotnet}"
O=reference/golden/ui/player-loader
ORACLE="tools/lazer-oracle/bin/lazer-oracle.dll"
run() { name=$1; shift; mkdir -p "$O/$name"; .tools/dotnet/dotnet.exe $ORACLE ui-tree player-loader --map reference/maps/linear.osu --times 0,100,500,1000 "$@" -o "$O/$name/player-loader.json"; }
run ref --reference-score 205:8
run ref-offset --reference-score 205:8 --offset-step 3@900
run ref-few --reference-score 10:8
for name in ref ref-offset; do
  step=""; [ "$name" = ref-offset ] && step="--offset-step 3@900"
  mkdir -p "$O/$name-iso"
  ORACLE_ISOLATE=1 ORACLE_ATLAS_LOG="$O/$name-iso/atlas.jsonl" .tools/dotnet/dotnet.exe $ORACLE ui-tree player-loader --map reference/maps/linear.osu --times 0,100,500,1000 --reference-score 205:8 $step --size 1920x1080 --pixels -o "$O/$name-iso/player-loader.json"
done
