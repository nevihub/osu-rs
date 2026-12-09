#!/bin/bash
# The four oracle captures of 2026-12-09: the results pp chart (map imported), the locally available replay button
# (realm twin sharing the made-up score's Hash), the second score panel (clicked to expand), and the player loader's
# track adjustments. Run beside the tests that read them: results_oracle_pp.rs, results_oracle_replay.rs,
# results_oracle_panel.rs, loader_oracle_track.rs. Each capture was run twice; the compared subtrees/probes are
# identical between the runs (the loader dump whole-file via same_dump.py; the results dumps in the named subtrees:
# PerformanceBreakdownChart, DownloadButton, ScorePanelList after results_subset.py at 1700/1900/2300/3000 ms).
# Run from the repo root:  bash crates/osu-lazer/check/capture_results_oracle.sh [<dotnet root>]
export DOTNET_ROOT="${1:-C:/Users/nevi/Documents/osu-rs/.tools/dotnet}"
X=${ORACLE:-V:/cargo-target/osu-rs-w5-oracle/lazer-oracle.exe}
M="$(pwd -W)/reference/maps/linear.osu"

# pp chart (ORACLE_RESULTS_IMPORT=1 imports the map; the "pp_chart" snapshot probe carries the chart's texts and Bar.Length values)
mkdir -p reference/golden/results-pp
echo '{"events":[{"t":1500,"type":"key","key":"Enter"}]}' > reference/golden/results-pp/script.json
ORACLE_RESULTS_IMPORT=1 "$X" ui-tree results --map "$M" --size 1920x1080 --step-ms 4 --hit-events \
  --script "$(pwd -W)/reference/golden/results-pp/script.json" --times 1900,2400,5000 \
  -o "$(pwd -W)/reference/golden/results-pp/results.json" 2>&1 | tail -2

# replay download button, locally available (ORACLE_RESULTS_LOCAL=1 also imports the map)
mkdir -p reference/golden/results-local
echo '{"events":[{"t":1500,"type":"move","to":"DownloadButton"},{"t":1500,"type":"click","button":"left"}]}' > reference/golden/results-local/script.json
ORACLE_RESULTS_LOCAL=1 "$X" ui-tree results --map "$M" --size 1280x720 --step-ms 4 --results-flair \
  --script "$(pwd -W)/reference/golden/results-local/script.json" --times 500,1000,1500,1700,2000,3000 \
  -o "$(pwd -W)/reference/golden/results-local/results.json" 2>&1 | tail -2

# expanded panel: a second made-up score, its contracted panel clicked at 1500 ms
mkdir -p reference/golden/results-second
echo '{"events":[{"t":1500,"type":"move","to":"ScorePanel","nth":1},{"t":1500,"type":"click","button":"left"}]}' > reference/golden/results-second/script.json
ORACLE_RESULTS_SECOND=1 "$X" ui-tree results --map "$M" --size 1280x720 --step-ms 4 --results-flair \
  --script "$(pwd -W)/reference/golden/results-second/script.json" --times 0,1000,1500,1700,1900,2300,3000 \
  -o "$(pwd -W)/reference/golden/results-second/results.json" 2>&1 | tail -2

# player loader track adjustments (the "track" snapshot probe rides on every player-loader run)
mkdir -p reference/golden/ui/player-loader/track
"$X" ui-tree player-loader --map "$M" --size 1920x1080 --step-ms 4 --freeze-player-load \
  --times 0,200,324,652,1000,1252,1800,2400,2600 \
  -o "$(pwd -W)/reference/golden/ui/player-loader/track/player-loader.json" 2>&1 | tail -2
echo done
