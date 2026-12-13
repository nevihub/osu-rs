#!/bin/sh
# Retry sync bench: 50 in-place retries (drift/wall/memory proxies)
# Usage: sh tools/bench/retry-sync.sh
# Prints RETRYBENCH lines from the tests and, on macOS, the test process's max RSS
# (memory growth across the 50 retries is in-process: sample count and restart count
# are asserted in the test; max RSS here is the whole test binary's peak).
set -eu
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$HOME/cargo-target-retry}
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-2}
if [ -x /usr/bin/time ]; then
  /usr/bin/time -l cargo nextest run --cargo-profile fasttest -j 2 -p osu-app --nocapture retry_sync
else
  cargo nextest run --cargo-profile fasttest -j 2 -p osu-app --nocapture retry_sync
fi
