#!/usr/bin/env bash
# Bloat budgets: exe size, dependencies, big files, our own (non-ported) lines per crate, shortcut notes.
# Exits 1 when a measure is over tools/check/bloat-budgets.json. See tools/check/bloat_budget.py.
#   bash tools/check/bloat-budget.sh               # verdict
#   bash tools/check/bloat-budget.sh --calibrate   # numbers only
set -euo pipefail
cd "$(dirname "$0")/../.."
exec python -I tools/check/bloat_budget.py "$@"
