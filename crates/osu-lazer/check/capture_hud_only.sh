#!/bin/bash
# Capture the HUD with its atlas log. From the repo root, pass a second argument to refresh just one skin.
#   bash crates/osu-lazer/check/capture_hud_only.sh [<dotnet root> [argon|classic|triangles]]
set -euo pipefail
export DOTNET_ROOT="${1:-${DOTNET_ROOT:-C:/Users/nevi/Documents/osu-rs/.tools/dotnet}}"
oracle=${ORACLE:-tools/lazer-oracle/bin/lazer-oracle.exe}
out=reference/golden/ui/hud-only
frames=(1000 2000 6300 6500 6700 9000 15000 30000)
times=$(IFS=,; echo "${frames[*]}")
case ${2:-all} in
    all) skins=(argon classic triangles) ;;
    argon|classic|triangles) skins=("$2") ;;
    *) echo "Unknown HUD skin: $2" >&2; exit 2 ;;
esac

# A timeout can leave PNGs for only the first few frames. Keep the last complete captures until every run succeeds.
mkdir -p "$out"
stage=$(mktemp -d "$out/.capture.XXXXXXXX")
trap 'rm -rf -- "$stage"' EXIT
for skin in "${skins[@]}"; do
    base="$stage/linear-$skin-1080"
    atlas="$stage/atlas-$skin.jsonl"
    if [[ $skin == argon ]]; then atlas="$stage/atlas.jsonl"; fi
    # Only Classic's mod icon is under the scrolling replay text.
    hide=0
    if [[ $skin == classic ]]; then hide=1; fi
    ORACLE_HIDE_REPLAY_OVERLAY=$hide ORACLE_ATLAS_LOG="$atlas" "$oracle" ui-tree player --only-present --pixels --hud-only \
        --map reference/maps/linear.osu --skin "$skin" --times "$times" --size 1920x1080 -o "$base.json" 2>&1 | tail -n 2
    files=("$atlas" "$base.json")
    for t in "${frames[@]}"; do files+=("$base.t$t.png"); done
    for file in "${files[@]}"; do
        [[ -s $file ]] || { echo "Missing or empty HUD capture: $file" >&2; exit 1; }
    done
done
mv -f -- "$stage"/* "$out/"
echo done
