#!/usr/bin/env bash
# Opt-in focused Miri, sanitizer and concurrency checks for compatible existing code.
# Unsupported toolchains/platforms are reported as not run; a check that matches no
# test or extra tests fails instead of passing silently.
#   bash tools/check/safety.sh                    # all runnable checks
#   bash tools/check/safety.sh --only concurrency # miri, asan, tsan, concurrency (alias: sanitizer)
#   bash tools/check/safety.sh --list             # exact tests and availability
#   bash tools/check/safety.sh --dry-run          # commands only
set -euo pipefail
cd "$(dirname "$0")/../.."
# Prefer python on Windows, where python3 can be the Microsoft Store stub.
if [ -z "${PYTHON:-}" ]; then
  if [ "${OS:-}" = Windows_NT ] && command -v python >/dev/null; then PYTHON=python
  elif command -v python3 >/dev/null; then PYTHON=python3
  else PYTHON=python
  fi
fi
exec "$PYTHON" -I tools/check/safety.py "$@"
