#!/bin/bash
# Captures lazer's skin sample lookup (`SkinManager.GetSample` chain) into reference/golden/sound-skin:
# the user test skin (`.assets/test-skins/sound-lookup`, made by make_sound_test_skin.py) in front of the
# classic skin, and each built-in skin alone. Make the skin first: python -I crates/osu-app/check/make_sound_test_skin.py
# Run from the repo root:  bash crates/osu-app/check/capture_sound_skin.sh [<out dir>] [<dotnet root>]
# Each golden is made from two fresh runs that must agree apart from wall_ms/host_time (checked below).
O="${1:-reference/golden/sound-skin}"
export DOTNET_ROOT="${2:-C:/Users/nevi/Documents/osu-rs/.tools/dotnet}"
X=${ORACLE:-C:/Users/nevi/Documents/osu-rs/tools/lazer-oracle/bin/Debug/net10.0/lazer-oracle.exe}
mkdir -p "$O" "$O-2"

"$X" ui-tree sound-skin --skin classic --skin-folder .assets/test-skins/sound-lookup --step-ms 4 --times 0 -o "$O/user.json" 2>&1 | tail -2
"$X" ui-tree sound-skin --skin classic --skin-folder .assets/test-skins/sound-lookup --step-ms 4 --times 0 -o "$O-2/user.json" 2>&1 | tail -2
for s in argon argon-pro triangles classic; do
  "$X" ui-tree sound-skin --skin $s --step-ms 4 --times 0 -o "$O/$s.json" 2>&1 | tail -2
  "$X" ui-tree sound-skin --skin $s --step-ms 4 --times 0 -o "$O-2/$s.json" 2>&1 | tail -2
done

python -I - "$O" "$O-2" <<'PY'
import json, sys
def load(p):
    d = json.load(open(p, encoding="utf-8"))
    d.pop("wall_ms", None)
    for s in d["snapshots"]:
        s.pop("host_time", None)
    return d
for name in ["user", "argon", "argon-pro", "triangles", "classic"]:
    a, b = load(f"{sys.argv[1]}/{name}.json"), load(f"{sys.argv[2]}/{name}.json")
    if a != b:
        print("DIFFERENT", name)
        sys.exit(1)
    print("SAME", name)
PY
