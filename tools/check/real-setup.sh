#!/bin/bash
# Renders offscreen play frames with the player's real skin (the one lazer has selected) in both presentations, and reports
# crashes and quiet fallbacks. No game window opens and no sound plays; the player's settings file is never touched.
# Usage (from the checkout to check):  bash tools/check/real-setup.sh [out-dir]
# Prints one line per picture and a last line "real-setup: N pictures, M problems". Exit 1 when there are problems.
set -uo pipefail
ROOT="$(git rev-parse --show-toplevel)"; cd "$ROOT"
case "$(uname -s 2>/dev/null)" in
  MINGW*|MSYS*|CYGWIN*) IS_WINDOWS=1 ;;
  *) if [ "${OS:-}" = "Windows_NT" ]; then IS_WINDOWS=1; else IS_WINDOWS=0; fi ;;
esac
if [ $# -ge 1 ] && [ -n "$1" ]; then
  OUT="$1"
elif [ "$IS_WINDOWS" = 1 ]; then
  OUT="${TMPDIR:-${TEMP:-/tmp}}/osu-rs-real-setup"
else
  # An isolated per-run folder on Unix, so concurrent runs and the player's files are never touched.
  OUT="$(mktemp -d "${TMPDIR:-/tmp}/osu-rs-real-setup.XXXXXX")" || exit 1
fi
mkdir -p "$OUT"
# $CARGO_TARGET_DIR is respected as given; the defaults keep the historical Windows folder on Windows and
# use this checkout's own target/ everywhere else (the .cargo/config V: folder is a Windows path).
if [ -z "${CARGO_TARGET_DIR:-}" ]; then
  if [ "$IS_WINDOWS" = 1 ]; then
    export CARGO_TARGET_DIR="V:/cargo-target/osu-rs-orch"
  else
    export CARGO_TARGET_DIR="$ROOT/target"
  fi
fi
cargo build -q --profile fasttest -p osu-app || { echo "real-setup: build failed"; exit 1; }
EXE_SUFFIX=""
[ "$IS_WINDOWS" = 1 ] && EXE_SUFFIX=".exe"
EXE="$CARGO_TARGET_DIR/fasttest/osu-app$EXE_SUFFIX"
# map:time pairs that reach circles, sliders (repeats, ticks, catmull), a spinner and stacks
SHOTS="catmull:9000 repeat_sliders:6000 spinner_heavy:5000 stacks:4000 bezier_heavy:3000"
pictures=0; problems=0
for look in lazer stable; do
  settings="$OUT/settings-$look.json"
  printf '{"presentation": "%s"}' "$look" > "$settings"
  for shot in $SHOTS; do
    map="${shot%%:*}"; at="${shot##*:}"; png="$OUT/$look-$map-$at.png"
    log="$(OSU_RS_SETTINGS="$settings" "$EXE" --mute --auto --osu "reference/maps/$map.osu" --png "$png" --at "$at" 2>&1)"; code=$?
    bad="$(printf '%s\n' "$log" | grep -iE "panicked|not yet implemented|cannot draw|not available|error" | head -2)"
    pictures=$((pictures + 1))
    # the skin drawn must be the one asked for: a skin of image files that came out as `skin: argon` is a quiet fallback
    drawn="$(printf '%s\n' "$log" | tr -d '\r' | grep -m1 '^skin:')"
    asked="$(printf '%s\n' "$log" | tr -d '\r' | grep -m1 '^skin requested:')"
    fallback=""
    if [ -z "$drawn" ] || [ -z "$asked" ]; then
      fallback="no skin line (drawn: ${drawn:-none}; requested: ${asked:-none})"
    elif [ "$drawn" = "skin: argon" ] && [[ "$asked" == *"(legacy)" ]]; then
      fallback="drew Argon, asked for ${asked#skin requested: }"
    fi
    if [ $code -ne 0 ] || [ -n "$bad" ] || [ ! -s "$png" ] || [ -n "$fallback" ]; then
      problems=$((problems + 1)); echo "PROBLEM $look $map@$at (exit $code): ${fallback:-${bad:-no picture}}"
    else
      echo "ok $png"
    fi
  done
done
probe() {  # <extra args...>: the skin lines of one run
  OSU_RS_SETTINGS="$OUT/settings-lazer.json" "$EXE" --mute --auto --osu reference/maps/linear.osu --png "$OUT/skin-probe.png" --at 1000 "$@" 2>&1 | tr -d '\r' | grep '^skin'
}
skin="$(probe)"
echo "${skin:-skin: (none reported)}"
# control: asking for Argon must draw Argon and say so (proves the lines above can tell the two apart)
control="$(probe --skin argon | grep -m1 '^skin:')"
if [ "$control" != "skin: argon" ]; then problems=$((problems + 1)); echo "PROBLEM --skin argon printed '${control:-no skin line}'"; fi
echo "real-setup: $pictures pictures, $problems problems, in $OUT"
[ $problems -eq 0 ]
