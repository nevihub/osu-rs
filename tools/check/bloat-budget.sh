#!/usr/bin/env bash
# Bloat budgets: exe size, dependencies, big files, our own (non-ported) lines per crate, shortcut notes.
# Exits 1 when a measure is over tools/check/bloat-budgets.json. See tools/check/bloat_budget.py.
#   bash tools/check/bloat-budget.sh               # verdict
#   bash tools/check/bloat-budget.sh --calibrate   # numbers only
set -euo pipefail
cd "$(dirname "$0")/../.."
# Prefer python on Windows, where python3 can be the Microsoft Store stub.
if [ -z "${PYTHON:-}" ]; then
  if [ "${OS:-}" = Windows_NT ] && command -v python >/dev/null; then PYTHON=python
  elif command -v python3 >/dev/null; then PYTHON=python3
  else PYTHON=python
  fi
fi
exec "$PYTHON" -I tools/check/bloat_budget.py "$@"
