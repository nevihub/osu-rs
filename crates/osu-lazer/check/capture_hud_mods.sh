#!/bin/bash
# Captures lazer's Player (autoplay) with the HUD's ModDisplay holding two mods (Autoplay and Hidden) into
# reference/golden/hud-mods-two: host 1000 ms (expanded spacing), 1450 ms (the 1200 ms delayed contraction has not begun
# on the gameplay clock), 1700 ms (mid-contraction) and 6200 ms (contracted), Argon skin, 4 ms steps.
# Run from the repo root:  bash crates/osu-lazer/check/capture_hud_mods.sh [<out dir>] [<dotnet root>]
# Two fresh runs must be identical apart from wall_ms/host_time.
O="${1:-reference/golden/hud-mods-two}"
export DOTNET_ROOT="${2:-C:/Users/nevi/Documents/osu-rs/.tools/dotnet}"
X=${ORACLE:-V:/cargo-target/lazer-oracle-w1/lazer-oracle.exe}
mkdir -p "$O"
P=$(cd "$O" && pwd -W)
"$X" ui-tree player --only-present --map "$(pwd -W)/reference/maps/linear.osu" --skin argon --size 1920x1080 --mods HD --times 1000,1450,1700,6200 --step-ms 4 -o "$P/two-mods.json" 2>&1 | tail -2
echo done
