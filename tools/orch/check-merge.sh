#!/bin/bash
# Runs the checks a merge must pass before its commit, over the touched crates, and prints one summary line per
# check, ready to paste into the commit message (the same lines are written to "$GIT_DIR/osu-check-lines.txt";
# in the main checkout that is .git/osu-check-lines.txt). Every check runs even when an earlier one fails;
# the exit code is 1 when any check failed.
#
# Usage (from the checkout to check):
#   bash tools/orch/check-merge.sh                  # staged changes (git diff --cached --name-only)
#   bash tools/orch/check-merge.sh --range <a>..<b> # a committed range instead
#   bash tools/orch/check-merge.sh --dry-run        # print what would run, run nothing
#
# Checks: clippy -D warnings and nextest --cargo-profile fasttest -j 2 for the touched crates, in
# $CARGO_TARGET_DIR when set, else V:/cargo-target/osu-rs-orch on Windows or <root>/target elsewhere, with
# CARGO_BUILD_JOBS=2 and OSU_RS_SETTINGS in an isolated temp folder ($TEMP on Windows, a fresh mktemp
# folder elsewhere); always bloat-budget.sh (with its --base growth check: the range start, or HEAD for
# staged changes); real-setup.sh when a path touches the playfield, HUD, skin, renderer or the play code
# in osu-app; speed-budget.sh when a path touches the playfield, HUD, renderer, fonts, audio or osu-app.
# OSU_RS_ALLOW_SKIP is unset for every child check: acceptance must fail on missing oracle evidence, never bless it as a skip.
set -uo pipefail

ROOT="$(git rev-parse --show-toplevel)"
cd "$ROOT" || exit 1
if [ -n "${OSU_RS_ALLOW_SKIP:-}" ]; then
  echo "check-merge: OSU_RS_ALLOW_SKIP was inherited; disabling it for acceptance (missing evidence must fail, not skip)"
fi
unset OSU_RS_ALLOW_SKIP
GIT_DIR_PATH="$(git rev-parse --git-dir)"

case "$(uname -s 2>/dev/null)" in
  MINGW*|MSYS*|CYGWIN*) IS_WINDOWS=1 ;;
  *) if [ "${OS:-}" = "Windows_NT" ]; then IS_WINDOWS=1; else IS_WINDOWS=0; fi ;;
esac
# $CARGO_TARGET_DIR is respected as given; the defaults keep the historical Windows folder on Windows and
# use this checkout's own target/ elsewhere (the .cargo/config V: folder is a Windows path).
if [ -n "${CARGO_TARGET_DIR:-}" ]; then
  ORCH_TARGET_DIR="$CARGO_TARGET_DIR"
elif [ "$IS_WINDOWS" = 1 ]; then
  ORCH_TARGET_DIR="V:/cargo-target/osu-rs-orch"
else
  ORCH_TARGET_DIR="$ROOT/target"
fi
CHECK_TMP=""
if [ "$IS_WINDOWS" = 1 ]; then
  ORCH_SETTINGS="${TEMP:-/tmp}/orch-settings.json"
else
  # Placeholder shown by --dry-run; a real run replaces it with a fresh mktemp folder (see below).
  ORCH_SETTINGS="${TMPDIR:-/tmp}/osu-rs-check-merge.XXXXXX/orch-settings.json"
fi

DRY_RUN=0
RANGE=""
BASE="HEAD"
while [ $# -gt 0 ]; do
  case "$1" in
    --dry-run)
      DRY_RUN=1
      ;;
    --range)
      [ $# -ge 2 ] || { echo "error: --range needs <a>..<b>" >&2; exit 2; }
      RANGE="$2"
      shift
      ;;
    --range=*)
      RANGE="${1#--range=}"
      ;;
    -h | --help)
      sed -n '2,18p' "$0"
      exit 0
      ;;
    *)
      echo "error: unknown argument: $1" >&2
      exit 2
      ;;
  esac
  shift
done

if [ -n "$RANGE" ]; then
  case "$RANGE" in
    *..*) ;;
    *)
      echo "error: --range needs <a>..<b>, got: $RANGE" >&2
      exit 2
      ;;
  esac
  BASE="${RANGE%%..*}"
  PATHS="$(git diff --name-only "$RANGE" || true)"
  SOURCE="range $RANGE"
else
  PATHS="$(git diff --cached --name-only || true)"
  SOURCE="staged changes"
fi

CRATES="$(printf '%s\n' "$PATHS" | sed -n 's|^crates/\([^/]*\)/.*|\1|p' | sort -u)"
WORKSPACE=0
if printf '%s\n' "$PATHS" | grep -qE '^(Cargo\.toml|Cargo\.lock)$'; then
  WORKSPACE=1
fi

# Which paths trigger the heavier checks (same sets as CLAUDE.md's speed and bloat watches, plus the play code).
REAL_SETUP=0
SPEED=0
if printf '%s\n' "$PATHS" | grep -qiE 'playfield|hud|skin|crates/osu-render/'; then
  REAL_SETUP=1
fi
if printf '%s\n' "$PATHS" | grep -qE '^crates/osu-app/src/(app\.rs|play\.rs|play/|playfield\.rs|game\.rs|frame\.rs|lazer_play\.rs|lazer_field\.rs|lazer_hud\.rs|offscreen)' || \
  printf '%s\n' "$PATHS" | grep -qE '^crates/osu-app/src/(legacy/(field|hud|skin|beatmap))'; then
  REAL_SETUP=1
fi
if printf '%s\n' "$PATHS" | grep -qiE 'playfield|hud|font|crates/osu-render/|crates/osu-audio/|crates/osu-app/'; then
  SPEED=1
fi

PKG_ARGS=()
CRATE_LIST=""
if [ "$WORKSPACE" = 1 ]; then
  CRATE_LIST="whole workspace (root Cargo.toml/Cargo.lock touched)"
else
  for c in $CRATES; do
    PKG_ARGS+=(-p "$c")
    if [ -n "$CRATE_LIST" ]; then
      CRATE_LIST="$CRATE_LIST, $c"
    else
      CRATE_LIST="$c"
    fi
  done
  [ -n "$CRATE_LIST" ] || CRATE_LIST="no crates"
fi

SUMMARY_FILE="$GIT_DIR_PATH/osu-check-lines.txt"
LOG_DIR="$GIT_DIR_PATH/osu-check-logs"

print_cmd() {
  printf '[dry-run] would run:'
  printf ' %q' "$@"
  printf '\n'
}

FAILURES=0
SUMMARY_LINES=""

add_summary() {
  SUMMARY_LINES="${SUMMARY_LINES}$1
"
  printf '%s\n' "$1"
}

LAST_LINE="" # set by run_logged: the last non-empty line of the check's log
run_logged() { # <log name> <command...>
  local name="$1"
  shift
  local log="$LOG_DIR/$name.log"
  LAST_LINE=""
  if [ "$DRY_RUN" = 1 ]; then
    print_cmd "$@"
    LAST_LINE="(last line of the check's output)"
    return 0
  fi
  printf '+ %s\n' "$*"
  if "$@" >"$log" 2>&1; then
    LAST_LINE="$(grep -v '^[[:space:]]*$' "$log" | tail -n 1)"
    return 0
  fi
  echo "--- last lines of $log:" >&2
  tail -n 20 "$log" >&2
  LAST_LINE="$(grep -v '^[[:space:]]*$' "$log" | tail -n 1)"
  return 1
}

echo "check-merge: $SOURCE"
echo "check-merge: touched paths:"
printf '%s\n' "$PATHS" | sed 's/^/  /'
echo "check-merge: crates: $CRATE_LIST"
echo "check-merge: real-setup: $([ "$REAL_SETUP" = 1 ] && echo triggered || echo not triggered); speed-budget: $([ "$SPEED" = 1 ] && echo triggered || echo not triggered)"

if [ "$DRY_RUN" = 1 ]; then
  printf '[dry-run] would export CARGO_TARGET_DIR=%s CARGO_BUILD_JOBS=2 OSU_RS_SETTINGS=%s and unset OSU_RS_ALLOW_SKIP\n' "$ORCH_TARGET_DIR" "$ORCH_SETTINGS"
else
  if [ "$IS_WINDOWS" = 0 ]; then
    CHECK_TMP="$(mktemp -d "${TMPDIR:-/tmp}/osu-rs-check-merge.XXXXXX")" || exit 1
    ORCH_SETTINGS="$CHECK_TMP/orch-settings.json"
    trap 'rm -rf "${CHECK_TMP:-}"' EXIT
  fi
  export CARGO_TARGET_DIR="$ORCH_TARGET_DIR"
  export CARGO_BUILD_JOBS=2
  export OSU_RS_SETTINGS="$ORCH_SETTINGS"
  mkdir -p "$(dirname "$OSU_RS_SETTINGS")" "$LOG_DIR"
  [ -f "$OSU_RS_SETTINGS" ] || printf '{}' >"$OSU_RS_SETTINGS"
  : >"$SUMMARY_FILE"
fi

# clippy and tests for the touched crates (skipped when no crate path was touched).
if [ "$WORKSPACE" = 0 ] && [ -z "$CRATES" ]; then
  add_summary "clippy -D warnings: skipped (no crate paths touched)"
  add_summary "tests nextest fasttest -j 2: skipped (no crate paths touched)"
else
  if run_logged clippy cargo clippy ${PKG_ARGS[@]+"${PKG_ARGS[@]}"} --all-targets -- -D warnings; then
    add_summary "clippy -D warnings ($CRATE_LIST): ok"
  else
    add_summary "clippy -D warnings ($CRATE_LIST): FAIL"
    FAILURES=$((FAILURES + 1))
  fi
  if run_logged tests cargo nextest run --cargo-profile fasttest ${PKG_ARGS[@]+"${PKG_ARGS[@]}"} -j 2; then
    TEST_LINE="$(grep -E 'tests run:|test run:' "$LOG_DIR/tests.log" 2>/dev/null | tail -n 1)"
    add_summary "tests nextest fasttest -j 2 ($CRATE_LIST): ok${TEST_LINE:+ — $TEST_LINE}"
  else
    add_summary "tests nextest fasttest -j 2 ($CRATE_LIST): FAIL"
    FAILURES=$((FAILURES + 1))
  fi
fi

if run_logged bloat bash tools/check/bloat-budget.sh --base "$BASE"; then
  add_summary "bloat-budget (--base $BASE): ok — $LAST_LINE"
else
  add_summary "bloat-budget (--base $BASE): FAIL — $LAST_LINE"
  FAILURES=$((FAILURES + 1))
fi

if [ "$REAL_SETUP" = 1 ]; then
  if run_logged real-setup bash tools/check/real-setup.sh; then
    add_summary "real-setup: ok — $LAST_LINE"
  else
    add_summary "real-setup: FAIL — $LAST_LINE"
    FAILURES=$((FAILURES + 1))
  fi
else
  add_summary "real-setup: skipped (no playfield, HUD, skin, renderer or osu-app play path touched)"
fi

if [ "$SPEED" = 1 ]; then
  if run_logged speed-budget bash tools/check/speed-budget.sh; then
    add_summary "speed-budget: ok — $LAST_LINE"
  else
    add_summary "speed-budget: FAIL — $LAST_LINE"
    FAILURES=$((FAILURES + 1))
  fi
else
  add_summary "speed-budget: skipped (no playfield, HUD, renderer, font, audio or osu-app path touched)"
fi

if [ "$DRY_RUN" = 1 ]; then
  echo "[dry-run] would write these lines to $SUMMARY_FILE:"
  printf '%s\n' "$SUMMARY_LINES"
  echo "[dry-run] nothing was run"
  exit 0
fi

printf '%s' "$SUMMARY_LINES" >"$SUMMARY_FILE"
echo "check-merge: summary lines written to $SUMMARY_FILE"
if [ "$FAILURES" -gt 0 ]; then
  echo "check-merge: $FAILURES check(s) failed"
  exit 1
fi
echo "check-merge: all checks passed"
