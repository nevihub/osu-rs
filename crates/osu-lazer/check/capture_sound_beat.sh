#!/bin/bash
# Captures the menu beat goldens into reference/golden: `sound-probe` (pure answers, no host),
# `sound-beat` (four recording BeatSyncedContainers under a fixed provider) and `cursor-particles`
# (LegacyCursorParticles alone under a mouse script). Checked by tests/it/sound_oracle_beat.rs and
# tests/it/playfield_oracle_particles.rs.
# Run from the repo root:  bash crates/osu-lazer/check/capture_sound_beat.sh [<dotnet root>]
# Each golden is made from two fresh runs that must agree apart from wall_ms/host_time (checked below;
# sound-probe must be byte-identical).
export DOTNET_ROOT="${1:-C:/Users/nevi/Documents/osu-rs/.tools/dotnet}"
X=${ORACLE:-C:/Users/nevi/Documents/osu-rs/tools/lazer-oracle/bin/Debug/net10.0/lazer-oracle.exe}
BEATS=$(python -c "print(','.join(str(i*250) for i in range(37)))")
PARTICLES=$(python -c "print(','.join(str(i*100) for i in range(33)))")

mkdir -p reference/golden/sound-probe reference/golden/sound-beat reference/golden/cursor-particles
"$X" sound-probe -o reference/golden/sound-probe/sound-probe.json 2>&1 | tail -2
"$X" sound-probe -o reference/golden/sound-probe/sound-probe-2.json 2>&1 | tail -2
cmp reference/golden/sound-probe/sound-probe.json reference/golden/sound-probe/sound-probe-2.json && echo "SAME sound-probe (byte-identical)"

"$X" ui-tree sound-beat --step-ms 4 --times "$BEATS" -o reference/golden/sound-beat/sound-beat.json 2>&1 | tail -2
"$X" ui-tree sound-beat --step-ms 4 --times "$BEATS" -o reference/golden/sound-beat/sound-beat-2.json 2>&1 | tail -2
"$X" ui-tree cursor-particles --skin classic --step-ms 4 --times "$PARTICLES" --script tools/lazer-oracle/scripts/cursor-particles.json -o reference/golden/cursor-particles/cursor-particles.json 2>&1 | tail -2
"$X" ui-tree cursor-particles --skin classic --step-ms 4 --times "$PARTICLES" --script tools/lazer-oracle/scripts/cursor-particles.json -o reference/golden/cursor-particles/cursor-particles-2.json 2>&1 | tail -2

python -I - <<'PY'
import json, sys
def load(p):
    d = json.load(open(p, encoding="utf-8"))
    d.pop("wall_ms", None)
    for s in d["snapshots"]:
        s.pop("host_time", None)
    return d
for name in ["sound-beat/sound-beat", "cursor-particles/cursor-particles"]:
    a, b = load(f"reference/golden/{name}.json"), load(f"reference/golden/{name}-2.json")
    if a != b:
        print("DIFFERENT", name)
        sys.exit(1)
    print("SAME", name)
PY
