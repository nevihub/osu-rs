# Source from a maintainer script after cd to the workspace root. Plain Cargo
# stays usable on a clean checkout without a scratch drive or a compiler cache.
case "$(uname -s 2>/dev/null)" in
  MINGW*|MSYS*|CYGWIN*) IS_WINDOWS=1 ;;
  *) if [ "${OS:-}" = Windows_NT ]; then IS_WINDOWS=1; else IS_WINDOWS=0; fi ;;
esac

# An explicitly empty wrapper disables caching, including on release runners.
if [ "$IS_WINDOWS" = 1 ] && [ -z "${RUSTC_WRAPPER+x}" ] && command -v sccache >/dev/null; then
  export RUSTC_WRAPPER=sccache
fi

osu_rs_build_dir() {
  if [ -n "${CARGO_TARGET_DIR:-}" ]; then
    printf '%s\n' "$CARGO_TARGET_DIR"
  elif [ "$IS_WINDOWS" = 1 ] && [ -d V:/ ]; then
    printf 'V:/cargo-target/%s\n' "$1"
  else
    printf '%s/target\n' "$ROOT"
  fi
}
