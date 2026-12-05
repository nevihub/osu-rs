#!/bin/bash
# Proves the `trace` comparator: an untouched pair of fresh runs must PASS, every planted error must FAIL, a sub-tolerance shift must PASS.
# usage: tools/ui-compare/prove-trace.sh <run1 dump.json> <run2 dump.json> <work dir>
# (dump pairs come from tools/ui-compare/capture-events.sh run twice)
set -u
A="$1"; B="$2"; W="$3"
D="$(dirname "$0")"
C="python -I $D/ui_compare.py"
rm -rf "$W"
cases=$(python -I "$D/plant_trace.py" "$B" "$W") || exit 2
bad=0
printf '%-16s %-9s %s\n' case expected result
for c in $cases; do
  case "$c" in control|shift_0.5ms) want=PASS ;; *) want=FAIL ;; esac
  out=$($C trace "$A" "$W/$c.json" --show 1); r=$?
  got=$([ "$r" = 0 ] && echo PASS || echo FAIL)
  mark=ok; [ "$got" = "$want" ] || { mark="WRONG"; bad=1; }
  printf '%-16s %-9s %-5s %s   %s\n' "$c" "$want" "$got" "$mark" "$(echo "$out" | tail -n 2 | head -n 1 | cut -c1-110)"
done
[ "$bad" = 0 ] && echo "PROOF OK" || echo "PROOF FAILED"
exit $bad
