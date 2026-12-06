#!/bin/sh
# Replay-file goldens: lazer writes a replay (.osr) from a frames file with its own LegacyScoreEncoder, reads it back with its own
# LegacyScoreDecoder, and judges the decoded frames in its real player, keeping the HitEvents of that play.
#
#   <map>.<profile>.osr               the file lazer wrote
#   <map>.<profile>.osr.decoded.json  the frames lazer's decoder read from it (and the mods)
#   <map>.<profile>.osr.judgements.json    the judgements of those frames (the `judge` command)
#   <map>.<profile>.osr.hitevents.json the HitEvents of that play (ORACLE_HIT_EVENTS)
#
# Runs everything twice into scratch folders, requires the two runs to be byte-identical, then copies into reference/golden.
# Usage (from the repo root, the oracle built into tools/lazer-oracle/bin):
#   DOTNET_ROOT=<repo>/.tools/dotnet sh tools/lazer-oracle/scripts/make-replay-golden.sh catmull.NM.mixed repeat_sliders.EZ.mixed ...
# Do not set OSU_RS_LAZER_DIR: the judge command does not use it and the headless host then fails to load rulesets.
set -e
ORACLE=tools/lazer-oracle/bin/lazer-oracle.exe
GOLDEN=reference/golden
SCRATCH="${TMPDIR:-${TEMP:-/tmp}}/replay-golden-$$"
mkdir -p "$SCRATCH/a" "$SCRATCH/b"

for base in "$@"; do
    map="${base%%.*}"
    frames="$GOLDEN/$base.frames.json"
    for run in a b; do
        out="$SCRATCH/$run"
        "$ORACLE" osr-encode "reference/maps/$map.osu" "$frames" -o "$out/$base.osr" >/dev/null
        "$ORACLE" osr-decode "reference/maps/$map.osu" "$out/$base.osr" -o "$out/$base.osr.decoded.json" >/dev/null
        # the headless host sometimes fails to load a ruleset when the PC is busy ("player did not finish loading"): try again
        tries=0
        until ORACLE_HIT_EVENTS="$out/$base.osr.hitevents.json" "$ORACLE" judge "reference/maps/$map.osu" "$out/$base.osr.decoded.json" -o "$out/$base.osr.judgements.json" >/dev/null; do
            tries=$((tries + 1))
            [ "$tries" -lt 4 ] || { echo "judge failed four times for $base" >&2; exit 1; }
        done
    done
    for f in "$base.osr" "$base.osr.decoded.json" "$base.osr.judgements.json" "$base.osr.hitevents.json"; do
        if cmp -s "$SCRATCH/a/$f" "$SCRATCH/b/$f"; then
            cp "$SCRATCH/a/$f" "$GOLDEN/$f"
            echo "same twice: $f"
        else
            echo "DIFFERENT between the two runs: $f" >&2
            exit 1
        fi
    done
done
rm -rf "$SCRATCH"
