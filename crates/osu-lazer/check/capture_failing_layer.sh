#!/bin/bash
# Captures lazer's Player on linear.osu with no input (health drains to zero; Argon skin, 4 ms steps) into reference/golden/fail-layer: 17 consecutive
# frames (host 7104..7168 ms) around the moment health falls under 0.2, so the `FailingLayer` (HUD, "fade to red at low health") shows its alpha
# lerp one frame at a time. Each snapshot's `player` block holds the health processor's value and the layer's own frame time and `Current`.
# Run from the repo root:  bash crates/osu-lazer/check/capture_failing_layer.sh [<out dir>] [<dotnet root>]
# Two fresh runs must be equal (apart from wall_ms): python -I crates/osu-lazer/check/same_dump.py A/fail.json B/fail.json
O="${1:-reference/golden/fail-layer}"
export DOTNET_ROOT="${2:-C:/Users/nevi/Documents/osu-rs/.tools/dotnet}"
X=${ORACLE:-V:/cargo-target/osu-rs-w1-oracle/lazer-oracle.exe}
mkdir -p "$O"
P=$(cd "$O" && pwd -W)
T=$(python -c "print(','.join(str(x) for x in range(7104, 7169, 4)))")
"$X" ui-tree fail --only-present --step-ms 4 --skin argon --size 1920x1080 --map "$(pwd -W)/reference/maps/linear.osu" --times "$T" -o "$P/fail.json" 2>&1 | tail -2
# the layer's own 400 ms fade-out with the setting off, caught while it runs (host 300..652 ms; the layer subtree is identical
# between two runs, a few unrelated nodes' alphas differ)
"$X" ui-tree fail --only-present --step-ms 4 --skin argon --size 1920x1080 --map "$(pwd -W)/reference/maps/linear.osu" --setting FadePlayfieldWhenHealthLow=off --times 300,404,552,652 -o "$P/fail-off-early.json" 2>&1 | tail -2
echo done
