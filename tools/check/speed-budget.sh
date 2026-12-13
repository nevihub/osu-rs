#!/usr/bin/env bash
# Speed budgets: playfield pass, renderer frame (with and without screen scaling), live pp, song select scroll, peak memory in play.
# Prints each measure (minimum of RUNS runs, default 3) against its budget in tools/check/speed-budgets.json; exits 1 on a miss.
# On a non-Windows host the memory group (Windows peak working-set/private counters) is reported as unsupported
# and not run; it is never reported as run. No PresentMon measure lives in this script.
# Needs a quiet PC for a verdict that means something: other builds running add time (the minimum of runs filters some of it).
#   bash tools/check/speed-budget.sh                      # all measures
#   bash tools/check/speed-budget.sh --only renderer      # one group (playfield, scroll, pp, renderer, memory)
#   bash tools/check/speed-budget.sh --runs 10 --calibrate   # spread of the measures, to set a budget
set -euo pipefail
cd "$(dirname "$0")/../.."
# Prefer python on Windows, where python3 can be the Microsoft Store stub.
if [ -z "${PYTHON:-}" ]; then
  if [ "${OS:-}" = Windows_NT ] && command -v python >/dev/null; then PYTHON=python
  elif command -v python3 >/dev/null; then PYTHON=python3
  else PYTHON=python
  fi
fi
exec "$PYTHON" tools/check/speed_budget.py "$@"
