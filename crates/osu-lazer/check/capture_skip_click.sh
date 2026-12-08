#!/bin/bash
# Captures lazer's Player (autoplay of linear.osu, Argon skin, 4 ms steps) while the script clicks the skip button (tools/lazer-oracle/scripts/
# skip-click.json) into reference/golden/ui/events/skip-click.json: the snapshots' gameplay_time shows the jump of the play (host 700 ms) and that
# the second click, after the skip period, does nothing. Run from the repo root:
#   bash crates/osu-lazer/check/capture_skip_click.sh [<out file>] [<dotnet root>]
# Two fresh runs must be equal apart from wall_ms: python -I crates/osu-lazer/check/same_dump.py A B
O="${1:-reference/golden/ui/events/skip-click.json}"
export DOTNET_ROOT="${2:-C:/Users/nevi/Documents/osu-rs/.tools/dotnet}"
X=${ORACLE:-tools/lazer-oracle/bin/lazer-oracle.exe}
mkdir -p "$(dirname "$O")"
"$X" ui-tree player --only-present --max-depth 1 --map "$(pwd -W)/reference/maps/linear.osu" --skin argon --step-ms 4 \
  --script tools/lazer-oracle/scripts/skip-click.json --times 300,500,696,700,704,708,800,1000,1496,1500,1504,1600 --size 1920x1080 -o "$O" 2>&1 | tail -2
echo done
