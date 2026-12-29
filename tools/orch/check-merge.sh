#!/bin/bash
# Runs the checks a merge must pass before its commit, over the touched crates, and prints one summary line per
# check, ready to paste into the commit message (the same lines are written to "$GIT_DIR/osu-check-lines.txt";
# in the main checkout that is .git/osu-check-lines.txt). Invalid fixtures stop acceptance before compilation;
# the exit code is 1 when any check failed.
#
# Usage (from the checkout to check):
#   bash tools/orch/check-merge.sh                  # staged changes (git diff --cached --name-only)
#   bash tools/orch/check-merge.sh --range <a>..<b> # a committed range instead
#   bash tools/orch/check-merge.sh --dry-run        # print what would run, run nothing
#
# Checks: clippy -D warnings and nextest --cargo-profile fasttest -j 2 for affected crates, in
# $CARGO_TARGET_DIR when set, else V:/cargo-target/osu-rs-orch when available on Windows or <root>/target, with
# CARGO_BUILD_JOBS=2 and OSU_RS_SETTINGS in a fresh temp folder for every run. Always runs
# bloat-budget.sh (with its --base growth check from the range start, or HEAD for
# staged changes); real-setup.sh when a path touches the playfield, HUD, skin, renderer or the play code
# in osu-app; speed-budget.sh when a path touches the playfield, HUD, renderer, fonts, audio or osu-app.
# OSU_RS_ALLOW_SKIP is unset for every child check: acceptance must fail on missing oracle evidence, never bless it as a skip.
set -uo pipefail

ROOT="$(git rev-parse --show-toplevel)"
cd "$ROOT" || exit 1
if [ -n "${OSU_RS_ALLOW_SKIP:-}" ]; then
  echo "check-merge: OSU_RS_ALLOW_SKIP was inherited; disabling it for acceptance (missing evidence must fail, not skip)"
fi
unset OSU_RS_ALLOW_SKIP OSU_DIFF_MAPS OSU_DIFF_REQUIRE_INPUT OSU_DIFF_LIVE OSU_JUDGE_DIR OSU_JUDGE_FILTER OSU_UI_FUZZ_SEEDS OSU_UI_FUZZ_FIRST
GIT_DIR_PATH="$(git rev-parse --git-dir)"

source "$ROOT/tools/orch/cargo-env.sh" || exit 1
ORCH_TARGET_DIR="$(osu_rs_build_dir osu-rs-orch)"
TEMP_ROOT="${TMPDIR:-/tmp}"
if [ "$IS_WINDOWS" = 1 ]; then TEMP_ROOT="${TEMP:-$TEMP_ROOT}"; fi
CHECK_TEMPLATE="$TEMP_ROOT/osu-rs-check-merge.XXXXXX"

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
if printf '%s\n' "$PATHS" | grep -qE '^(Cargo\.toml|Cargo\.lock|\.cargo/config\.toml)$'; then
  WORKSPACE=1
fi

# Which paths trigger the heavier checks (same sets as CLAUDE.md's speed and bloat watches, plus the play code).
REAL_SETUP=0
SPEED=0
if printf '%s\n' "$PATHS" | grep -qiE 'playfield|hud|skin|crates/osu-render/'; then
  REAL_SETUP=1
fi
if printf '%s\n' "$PATHS" | grep -qE '^crates/osu-app/src/(app\.rs|app/|play\.rs|play/|playfield\.rs|game\.rs|frame\.rs|lazer_play\.rs|lazer_field\.rs|lazer_hud\.rs|offscreen)' || \
  printf '%s\n' "$PATHS" | grep -qE '^crates/osu-app/src/(legacy/(field|hud|skin|beatmap))'; then
  REAL_SETUP=1
fi
if printf '%s\n' "$PATHS" | grep -qiE 'playfield|hud|font|crates/osu-render/|crates/osu-audio/|crates/osu-app/'; then
  SPEED=1
fi

if [ -z "${PYTHON:-}" ]; then
  if [ "$IS_WINDOWS" = 1 ]; then PYTHON=python; else PYTHON=python3; fi
fi
if printf '%s\n' "$PATHS" | grep -qE '^(reference/|tools/ci/needs-reference-data\.txt$|tools/(differential|lazer-oracle|test-support)/)'; then
  WORKSPACE=1
elif [ "$WORKSPACE" = 0 ] && [ -n "$CRATES" ]; then
  CRATES="$("$PYTHON" -I tools/differential/downstream.py $CRATES)" || exit 1
  # Native Windows Python writes CRLF, and Bash keeps the CR in each package name.
  CRATES="${CRATES//$'\r'/}"
fi

PKG_ARGS=()
CRATE_LIST=""
if [ "$WORKSPACE" = 1 ]; then
  CRATE_LIST="whole workspace (shared inputs touched)"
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
  if [ "$DRY_RUN" = 1 ]; then return 0; fi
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
  printf '[dry-run] would export CARGO_TARGET_DIR=%s CARGO_BUILD_JOBS=2 OSU_RS_SETTINGS=%s and unset OSU_RS_ALLOW_SKIP\n' "$ORCH_TARGET_DIR" "$CHECK_TEMPLATE/orch-settings.json"
else
  CHECK_TMP="$(mktemp -d "$CHECK_TEMPLATE")" || exit 1
  trap 'rm -rf -- "$CHECK_TMP"' EXIT
  ORCH_SETTINGS="$CHECK_TMP/orch-settings.json"
  if [ "$IS_WINDOWS" = 1 ] && command -v cygpath >/dev/null; then
    ORCH_SETTINGS="$(cygpath -m "$ORCH_SETTINGS")" || exit 1
  fi
  export CARGO_TARGET_DIR="$ORCH_TARGET_DIR"
  export CARGO_BUILD_JOBS=2
  export OSU_RS_SETTINGS="$ORCH_SETTINGS"
  mkdir -p "$LOG_DIR" || exit 1
  printf '{}' >"$OSU_RS_SETTINGS" || exit 1
  : >"$SUMMARY_FILE"
fi

review_diff() {
  local base=("--cached") review=()
  if [ -n "$RANGE" ]; then base=("$RANGE"); fi
  if [ -n "${OSU_RS_EVIDENCE_REVIEW:-}" ]; then review=(--review "$OSU_RS_EVIDENCE_REVIEW"); fi
  git diff --no-ext-diff --no-textconv --binary "${base[@]}" >"$LOG_DIR/change.diff" || return 1
  if [ ! -s "$LOG_DIR/change.diff" ]; then
    [ -z "$PATHS" ] || return 1
    echo "empty change"
    return 0
  fi
  "$PYTHON" -I tools/check/evidence_guard.py diff "$LOG_DIR/change.diff" \
    --author "${OSU_RS_AUTHOR:-$(git config user.name || true)}" ${review[@]+"${review[@]}"}
}

run_tests() {
  cargo nextest list --locked --cargo-profile fasttest ${PKG_ARGS[@]+"${PKG_ARGS[@]}"} \
    --message-format json >"$LOG_DIR/inventory.json" || return 1
  NEXTEST_EXPERIMENTAL_LIBTEST_JSON=1 cargo nextest run --locked --cargo-profile fasttest ${PKG_ARGS[@]+"${PKG_ARGS[@]}"} \
    -j 2 --message-format libtest-json-plus >"$LOG_DIR/results.jsonl"
}

if run_logged evidence review_diff; then
  add_summary "evidence review: ok — $LAST_LINE"
else
  add_summary "evidence review: FAIL — $LAST_LINE"
  FAILURES=$((FAILURES + 1))
fi

if run_logged architecture "$PYTHON" -I -B tools/check/architecture.py &&
   run_logged test-map "$PYTHON" -I -B tools/check/architecture.py --check-map &&
   run_logged check-tools "$PYTHON" -I -B -m unittest discover -s tools/check &&
   run_logged verify-tools "$PYTHON" -I -B -m unittest discover -s tools/verify; then
  add_summary "architecture and verification tools: ok"
else
  add_summary "architecture and verification tools: FAIL"
  exit 1
fi

if run_logged fixtures "$PYTHON" -I tools/differential/fixtures.py; then
  add_summary "fixture integrity: ok — $LAST_LINE"
else
  add_summary "fixture integrity: FAIL"
  exit 1
fi

if ! run_logged differential-tools "$PYTHON" -I -B -m unittest discover -s tools/differential; then
  add_summary "differential runner tests: FAIL"
  FAILURES=$((FAILURES + 1))
else
  add_summary "differential runner tests: ok"
fi

# Test affected packages including consumers of changed crates.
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
  if run_logged tests run_tests; then
    add_summary "tests nextest fasttest -j 2 ($CRATE_LIST): ok${LAST_LINE:+ — $LAST_LINE}"
    scope=(--crates "$CRATES")
    if [ "$WORKSPACE" = 1 ]; then scope=(--workspace); fi
    if run_logged private "$PYTHON" -I tools/check/evidence_guard.py verify-private \
       --inventory "$LOG_DIR/inventory.json" --results "$LOG_DIR/results.jsonl" "${scope[@]}"; then
      add_summary "private reference tests: ok — $LAST_LINE"
    else
      add_summary "private reference tests: FAIL — $LAST_LINE"
      FAILURES=$((FAILURES + 1))
    fi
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
  echo "[dry-run] would write results to $SUMMARY_FILE"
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
