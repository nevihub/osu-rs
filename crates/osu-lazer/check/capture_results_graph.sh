#!/bin/bash
# Captures lazer's HitEventTimingDistributionGraph alone (`ui-tree results-graph`: the graph over catmull.osu's synthetic hit
# events, 800x150 at 100,100) into reference/golden/results-graph: snapshots during the bars' 300 ms OutQuint fill-in
# (rows "Results: hit error distribution graph"). In the full results screen the fill starts when the panel's async content
# lands (wall time), so only the settled heights could be compared there; alone on the stepped clock the growth is exact.
# Run from the repo root:  bash crates/osu-lazer/check/capture_results_graph.sh [<out dir>] [<dotnet root>]
# Two fresh runs must be equal apart from wall_ms/host_time: python -I crates/osu-lazer/check/same_dump.py A/graph.json B/graph.json
O="${1:-reference/golden/results-graph}"
export DOTNET_ROOT="${2:-C:/Users/nevi/Documents/osu-rs/.tools/dotnet}"
X=${ORACLE:-V:/cargo-target/osu-rs-w1-oracle/lazer-oracle.exe}
mkdir -p "$O"
P=$(cd "$O" && pwd -W)
"$X" ui-tree results-graph --step-ms 4 --map "$(pwd -W)/reference/maps/catmull.osu" --size 1920x1080 \
  --times 0,100,200,300,400,1000 -o "$P/graph.json" 2>&1 | tail -2
echo done
