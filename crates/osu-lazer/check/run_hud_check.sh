#!/bin/bash
# Runs the HUD check for one or all sets and compares with the oracle's HUD subtree.
# Run from the repo root:  bash crates/osu-lazer/check/run_hud_check.sh [<out dir>] [<set> <height>]...
#   no set given: all six (linear-argon, linear-triangles, spinner-argon at 1080 and 720)
# Needs reference/golden/ui/hud (crates/osu-lazer/check/capture_hud.sh makes it). Prints one summary line per snapshot.
OUT="${1:-${TMPDIR:-/tmp}/hudcheck}"
shift
mkdir -p "$OUT/golden"
if [ $# -eq 0 ]; then
  set -- linear-argon 1080 linear-triangles 1080 spinner-argon 1080 linear-argon 720 linear-triangles 720 spinner-argon 720
fi
while [ $# -ge 2 ]; do
  s=$1; h=$2; shift 2
  cargo run -q --release -p osu-lazer --example hud_check -- "$OUT" "$s" "$h" $HUD_ARGS >/dev/null || exit 1
  python -I crates/osu-lazer/check/hud_subset.py "reference/golden/ui/hud/$s-$h.json" "$OUT/golden/$s-$h.json" >/dev/null
  echo "== $s $h"
  python -I tools/ui-compare/ui_compare.py tree --show "${SHOW:-0}" "$OUT/golden/$s-$h.json" "$OUT/$s-$h.json" | grep -E "^tree|failures by"
done
