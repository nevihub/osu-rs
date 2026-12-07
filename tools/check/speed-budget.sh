#!/usr/bin/env bash
# Speed budgets: playfield pass, renderer frame (with and without screen scaling), live pp, song select scroll, peak memory in play.
# Prints each measure (minimum of RUNS runs, default 3) against its budget in tools/check/speed-budgets.json; exits 1 on a miss.
# Needs a quiet PC for a verdict that means something: other builds running add time (the minimum of runs filters some of it).
#   bash tools/check/speed-budget.sh                      # all measures
#   bash tools/check/speed-budget.sh --only renderer      # one group (playfield, scroll, pp, renderer, memory)
#   bash tools/check/speed-budget.sh --runs 10 --calibrate   # spread of the measures, to set a budget
set -euo pipefail
cd "$(dirname "$0")/../.."
exec python tools/check/speed_budget.py "$@"
