#!/bin/bash
# Captures the standard set of ui-tree targets (JSON + PNG) into one folder.
# usage: tools/ui-compare/capture-all.sh <out dir> [oracle exe]
# Needs DOTNET_ROOT (the project-local .NET 10) for a built oracle exe: the oracle is built with
#   .tools/dotnet/dotnet.exe build tools/lazer-oracle -c Release -o <folder>
set -u
O="${1:?out dir}"
X="${2:-${ORACLE_EXE:-V:/cargo-target/ui-shot-bin/lazer-oracle.exe}}"
M="${ORACLE_MAPS:-reference/maps}"
export DOTNET_ROOT="${DOTNET_ROOT:-C:/Users/nevi/Documents/osu-rs/.tools/dotnet}"
mkdir -p "$O"
ARGS="${ORACLE_EXTRA:---pixels}"
fail=0
run() { name=$1; shift; "$X" ui-tree "$@" $ARGS -o "$O/$name.json" || { echo "FAIL $name"; fail=1; }; }
run hud-argon     hud    --map "$M/linear.osu" --times 0,500,2000
run pause         pause  --map "$M/linear.osu" --times 0,500
run results       results --map "$M/linear.osu" --times 0,500,2000
run player-classic player --map "$M/linear.osu" --only-present --skin classic --times 3000,6000,10000
run player-argon  player --map "$M/linear.osu" --only-present --skin argon --times 3000,6000,10000
run player-spinner-argon   player --map "$M/spinner_heavy.osu" --only-present --skin argon --times 43900,44600,45300
run player-spinner-classic player --map "$M/spinner_heavy.osu" --only-present --skin classic --times 43900,44600,45300
run fail          fail   --map "$M/linear.osu" --only-present --times 4000,8000,12000
run player-loader player-loader --map "$M/linear.osu" --times 0,1000,3000
run main-menu     main-menu --times 0,1000,3000
run main-menu-top main-menu-top --times 0,1000,3000
run song-select   song-select --map "$M/linear.osu" --times 0,1000
exit $fail
