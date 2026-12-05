#!/bin/bash
# Proves the comparator: an untouched pair of fresh runs must PASS, every planted error must FAIL.
# usage: tools/ui-compare/prove.sh <run1 dump.json> <snapshot index> <run2 dump.json> <work dir>
# (dump pairs come from tools/ui-compare/capture-all.sh run twice)
set -u
A="$1"; SI="$2"; B="$3"; W="$4"
C="python -I $(dirname "$0")/ui_compare.py"
rm -rf "$W"
python -I "$(dirname "$0")/plant.py" "$A" "$SI" "$W" "$B" || exit 2
bad=0
echo "== untouched pair (same snapshot, two fresh runs): must PASS"
$C pair "$W/control/planted.json" "$W/fresh-run/planted.json" --show 3 | tail -n 4; r=${PIPESTATUS[0]}
[ "$r" = 0 ] || { echo "UNEXPECTED FAIL"; bad=1; }
for e in move glyph alpha clip; do
  node=$(cat "$W/$e/node")
  echo
  echo "== planted '$e' in node $node: must FAIL (tree check, then pixel check with the node's region)"
  $C tree "$W/control/planted.json" "$W/$e/planted.json" --show 2 | cut -c1-200; r=${PIPESTATUS[0]}
  [ "$r" = 1 ] || { echo "NOT DETECTED by the tree check"; bad=1; }
  $C png "$W/control/$(ls "$W/control" | grep png$)" "$W/$e/$(ls "$W/$e" | grep png$)" --dump "$W/control/planted.json" --snap 0 --region "planted=@path:$node" --auto-depth 0 | cut -c1-200; r=${PIPESTATUS[0]}
  [ "$r" = 1 ] || { echo "NOT DETECTED by the pixel check"; bad=1; }
done
echo
[ "$bad" = 0 ] && echo "PROOF OK: control passes, 4 of 4 planted errors fail in both checks" || echo "PROOF FAILED"
exit $bad
