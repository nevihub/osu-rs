#!/bin/bash
# Captures lazer's OsuResumeOverlay (`ui-tree resume`: a live play of linear.osu, Argon skin, 4 ms steps, paused at 4500 ms; the script
# clicks Continue at 5000 and the orange cursor at 6800) into reference/golden/resume: the overlay's subtree at 12 times.
# Run from the repo root:  bash crates/osu-lazer/check/capture_resume.sh [<out dir>] [<dotnet root>]
# Two fresh runs must be equal (apart from wall_ms): python -I crates/osu-lazer/check/same_dump.py A/resume.json B/resume.json
O="${1:-reference/golden/resume}"
export DOTNET_ROOT="${2:-C:/Users/nevi/Documents/osu-rs/.tools/dotnet}"
X=${ORACLE:-V:/cargo-target/osu-rs-w1-oracle/lazer-oracle.exe}
mkdir -p "$O"
P=$(cd "$O" && pwd -W)
"$X" ui-tree resume --only-present --pause-at 4500 --step-ms 4 --skin argon --size 1920x1080 --map "$(pwd -W)/reference/maps/linear.osu" \
  --script tools/lazer-oracle/scripts/resume-events.json \
  --times 5004,5100,5300,5600,6000,6400,6500,6800,6804,6900,7100,7500 -o "$P/resume.json" 2>&1 | grep -v "^pause-at" | tail -3
echo done
