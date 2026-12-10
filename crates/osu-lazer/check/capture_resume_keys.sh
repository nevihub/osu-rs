#!/bin/bash
# Captures lazer's OsuResumeOverlay resumed by hit keys (`ui-tree resume`: a live play of linear.osu, Argon skin, 4 ms steps, paused
# at 4500; the script clicks Continue at 5000, presses Z off the orange cursor at 6000 and X on it at 6800) into
# reference/golden/resume: the overlay's subtree at 12 times and the trace (OsuAction LeftButton unhandled, RightButton handled by
# OsuClickToResumeCursor).
# Run from the repo root:  bash crates/osu-lazer/check/capture_resume_keys.sh [<out dir>] [<dotnet root>]
# Two fresh runs must be equal (apart from wall_ms): python -I crates/osu-lazer/check/same_dump.py A/resume-keys.json B/resume-keys.json
O="${1:-reference/golden/resume}"
export DOTNET_ROOT="${2:-C:/Users/nevi/Documents/osu-rs/.tools/dotnet}"
X=${ORACLE:-V:/cargo-target/osu-rs-w1-oracle/lazer-oracle.exe}
mkdir -p "$O"
P=$(cd "$O" && pwd -W)
"$X" ui-tree resume --only-present --pause-at 4500 --step-ms 4 --skin argon --size 1920x1080 --map "$(pwd -W)/reference/maps/linear.osu" \
  --script tools/lazer-oracle/scripts/resume-keys.json \
  --times 5004,5100,5300,5600,6000,6400,6500,6800,6804,6900,7100,7500 -o "$P/resume-keys.json" 2>&1 | grep -v "^pause-at" | tail -3
echo done
