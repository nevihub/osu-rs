#!/bin/bash
# Captures lazer's Player (autoplay) of linear.osu at the times that catch the skip overlay's FadeContainer mid-fade, tree only (no pixels), into
# reference/golden/ui/hud-skip: the Argon skin at 1920x1080. Host time 300..1456 is gameplay time 47..1200 ms: the FadeContainer
# hides the button a second after it loaded (FadeOut 1000 ms OutExpo), so 1256 and 1456 are 4 ms and 204 ms into that fade.
# Run from the repo root:  bash crates/osu-lazer/check/capture_hud_skip.sh [<dotnet root>] [<out dir>]
# ORACLE=<path> picks another build of the oracle (it needs an absolute --map path).
export DOTNET_ROOT="${1:-C:/Users/nevi/Documents/osu-rs/.tools/dotnet}"
O="${2:-reference/golden/ui/hud-skip}"
mkdir -p "$O"
timeout 300 "${ORACLE:-tools/lazer-oracle/bin/lazer-oracle.exe}" ui-tree player --only-present \
  --map "$(pwd -W)/reference/maps/linear.osu" --skin argon --times 300,420,556,756,1256,1456 --size 1920x1080 -o "$O/linear-argon-1080.json" 2>&1 | tail -2
echo done
