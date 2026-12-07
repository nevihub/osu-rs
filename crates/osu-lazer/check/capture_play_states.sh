#!/bin/bash
# Captures lazer's Player (Argon skin, 4 ms steps) playing a PERTURBED replay (reference/golden/<map>.NM.mixed.frames.json: late and
# missed clicks, dropped sliders) into reference/golden/ui/play-states: Ok, Meh and Miss judgement pieces, missed and late-hit circles,
# a dropped slider's ball and follow circle, follow points around them.
# Run from the repo root:  bash crates/osu-lazer/check/capture_play_states.sh [<out dir>] [<dotnet root>]
# Two fresh runs must be equal (apart from wall_ms): pass another <out dir> for the second run and compare each pair with
#   python -I crates/osu-lazer/check/same_dump.py A.json B.json
O="${1:-reference/golden/ui/play-states}"
export DOTNET_ROOT="${2:-C:/Users/nevi/Documents/osu-rs/.tools/dotnet}"
X=${ORACLE:-C:/Users/nevi/Documents/osu-rs/tools/lazer-oracle/bin/lazer-oracle.exe}
P=$(pwd -W)  # the oracle changes its working folder: --map and --replay must be ABSOLUTE paths (a relative --replay makes the host spin)
M=$P/reference/maps
G=$P/reference/golden
mkdir -p "$O"
run() { name=$1; shift; "$X" ui-tree player --only-present --step-ms 4 --skin argon --size 1920x1080 "$@" -o "$O/$name.json" 2>&1 | tail -2; }
# HOST times (--times are host times: gameplay time + 2220 ms for this map, the lead-in); the gameplay times are just after a Meh (297), a Miss (2800, 4864), a dropped slider repeat (5565), an Ok (15106, 17416) of the mixed profile
run mixed --map $M/repeat_sliders.osu --replay $G/repeat_sliders.NM.mixed.frames.json --times 2536,2620,2872,5032,5120,5420,7100,7180,7520,7800,7920,8120,17340,17470,17720,19650,19820
echo done
