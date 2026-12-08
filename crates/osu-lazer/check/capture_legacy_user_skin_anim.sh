#!/bin/bash
# Captures lazer's Player (autoplay, 4 ms steps, user skin `anim-judgements` in front of the classic skin: hit300-0..5, AnimationFramerate 5)
# into reference/golden/ui/legacy-user-skin-anim: the judgement of linear.osu's first circle (map time 6410, snapshot time 6666) over its animation (frames of 1000/60 ms,
# not looping, no piece transforms). Tree only (no pixels). Make the skin first: python -I crates/osu-lazer/check/make_test_skins.py
# Run from the repo root:  bash crates/osu-lazer/check/capture_legacy_user_skin_anim.sh [<out dir>] [<dotnet root>]
# Two fresh runs must be equal: python -I crates/osu-lazer/check/same_dump.py A.json B.json
O="${1:-reference/golden/ui/legacy-user-skin-anim}"
export DOTNET_ROOT="${2:-C:/Users/nevi/Documents/osu-rs/.tools/dotnet}"
X=${ORACLE:-C:/Users/nevi/Documents/osu-rs/tools/lazer-oracle/bin/Debug/net10.0/lazer-oracle.exe}
mkdir -p "$O"
"$X" ui-tree player --only-present --step-ms 4 --skin classic --skin-folder .assets/test-skins/anim-judgements --size 1920x1080 \
  --map reference/maps/linear.osu --times 6663,6667,6671,6675,6683,6691,6699,6707,6715,6723,6731,6739,6755,6771,6803,6851,6931,7100 -o "$O/judgement.json" 2>&1 | tail -2
