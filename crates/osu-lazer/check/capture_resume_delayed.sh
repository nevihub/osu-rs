#!/bin/bash
# Captures lazer's DelayedResumeOverlay (`ui-tree resume --mods AP`: a live play of linear.osu with Autopilot, Argon skin, 4 ms
# steps, paused at 4500 ms; the script clicks Continue at 5000 and clicks the centre at 6200, which changes nothing) into
# reference/golden/resume: the overlay's subtree at 17 times through the countdown (start, each count's boundary, the fade out)
# and the trace (the Gameplay/resume-countdown samples at 5200, 5868, 6536 and 7200).
# Run from the repo root:  bash crates/osu-lazer/check/capture_resume_delayed.sh [<out dir>] [<dotnet root>]
# Two fresh runs must be equal (apart from wall_ms): python -I crates/osu-lazer/check/same_dump.py A/resume-delayed.json B/resume-delayed.json
O="${1:-reference/golden/resume}"
export DOTNET_ROOT="${2:-C:/Users/nevi/Documents/osu-rs/.tools/dotnet}"
X=${ORACLE:-V:/cargo-target/osu-rs-w1-oracle/lazer-oracle.exe}
mkdir -p "$O"
P=$(cd "$O" && pwd -W)
"$X" ui-tree resume --only-present --pause-at 4500 --step-ms 4 --skin argon --size 1920x1080 --map "$(pwd -W)/reference/maps/linear.osu" --mods AP \
  --script tools/lazer-oracle/scripts/resume-delayed-events.json \
  --times 5004,5100,5196,5200,5600,5864,5868,6200,6532,6536,6900,7196,7200,7204,7350,7500,7800 -o "$P/resume-delayed.json" 2>&1 | grep -v "^pause-at" | tail -3
echo done
