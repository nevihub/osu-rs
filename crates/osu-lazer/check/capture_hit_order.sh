#!/bin/bash
# Captures lazer's Player (Argon skin, autoplay, 4 ms steps) on a made-up map whose objects share start times, into
# reference/golden/ui/hit-order: the draw order of the hit object container (`HitObjectContainer.Compare`: start time, then the reverse of the order added:
# crates/osu-lazer/src/hit_object_order.rs). ties.osu has three circles on 2000, a stacked pair
# (3000), and a slider with two circles on 4000. Also writes the map's autoplay (ties.NM.autoplay.json) for the Rust side.
# Run from the repo root:  bash crates/osu-lazer/check/capture_hit_order.sh [<out dir>] [<dotnet root>]
# Two fresh runs must be equal (apart from wall_ms): pass another <out dir> for the second run and compare with
#   python -I crates/osu-lazer/check/same_dump.py A/ties.json B/ties.json
O="${1:-reference/golden/ui/hit-order}"
export DOTNET_ROOT="${2:-C:/Users/nevi/Documents/osu-rs/.tools/dotnet}"
X=${ORACLE:-C:/Users/nevi/Documents/osu-rs/tools/lazer-oracle/bin/lazer-oracle.exe}
mkdir -p "$O"
cat > "$O/ties.osu" <<'E'
osu file format v14

[General]
AudioFilename: audio.mp3
AudioLeadIn: 0
PreviewTime: 0
Countdown: 0
SampleSet: Normal
StackLeniency: 0.7
Mode: 0

[Difficulty]
HPDrainRate:5
CircleSize:4
OverallDifficulty:8
ApproachRate:9
SliderMultiplier:1.4
SliderTickRate:1

[Events]
//Background and Video events

[TimingPoints]
0,500,4,2,1,60,1,0

[Colours]
Combo1 : 255,128,128
Combo2 : 128,255,128

[HitObjects]
200,192,2000,5,0
256,192,2000,1,0
312,192,2000,1,0
100,100,2600,5,0
100,100,3000,1,0
300,200,4000,6,0,L|380:200,1,80
340,150,4000,1,0
200,250,4000,1,0
200,250,4600,5,0
E
P=$(cd "$O" && pwd -W)  # the oracle changes its working folder: --map must be an ABSOLUTE path
"$X" autoplay "$P/ties.osu" -o "$P/ties.NM.autoplay.json" 2>&1 | tail -1
# HOST times (--times are host times: gameplay time + 256 ms for this map): gameplay 1644 and 1844 (three circles on 2000), 3444 and 3644 and 3844 (the stack and the three objects on 4000)
"$X" ui-tree player --only-present --step-ms 4 --skin argon --size 1920x1080 --map "$P/ties.osu" --times 1900,2100,3700,3900,4100 -o "$P/ties.json" 2>&1 | tail -2
echo done
