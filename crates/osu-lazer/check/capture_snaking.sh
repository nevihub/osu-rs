#!/bin/bash
# Captures lazer's Player (autoplay) of linear.osu with snaking in and out separated, tree only (no pixels), into
# reference/golden/settings-effects: snaking-in-only.json (`osu:SnakingInSliders=on,osu:SnakingOutSliders=off`) and
# snaking-out-only.json (in off, out on). Snapshots (host ms; gameplay = host - 256) catch the first slider
# (6016-6312, preempt 750) mid snake-in (5392: the window is start-preempt .. +preempt/3), mid-play (6100),
# mid snake-out on its last span (6260), the 6805 slider mid snake-in (6680) and mid snake-out (6900), and the
# 7200/7594 sliders mid snake-in (7076) and mid snake-out (7300, 7692).
# Run from the repo root:  bash crates/osu-lazer/check/capture_snaking.sh [<dotnet root>] [<out dir>]
# ORACLE=<path> picks the oracle binary (it needs an absolute --map path).
export DOTNET_ROOT="${1:-C:/Users/nevi/Documents/osu-rs/.tools/dotnet}"
O="${2:-reference/golden/settings-effects}"
mkdir -p "$O"
X="${ORACLE:-tools/lazer-oracle/bin/lazer-oracle.exe}"
TIMES="5646,6356,6516,6936,7156,7331,7556,7946"
timeout 300 "$X" ui-tree player --only-present \
  --map "$(pwd -W)/reference/maps/linear.osu" --skin argon --size 1920x1080 --step-ms 4 \
  --setting "osu:SnakingInSliders=on,osu:SnakingOutSliders=off" \
  --times "$TIMES" -o "$O/snaking-in-only.json" 2>&1 | tail -2
timeout 300 "$X" ui-tree player --only-present \
  --map "$(pwd -W)/reference/maps/linear.osu" --skin argon --size 1920x1080 --step-ms 4 \
  --setting "osu:SnakingInSliders=off,osu:SnakingOutSliders=on" \
  --times "$TIMES" -o "$O/snaking-out-only.json" 2>&1 | tail -2
echo done
