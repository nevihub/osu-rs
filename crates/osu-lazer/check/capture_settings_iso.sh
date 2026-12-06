#!/bin/bash
# Captures the settings panel alone over black (ORACLE_ISOLATE=1) with its pixels and the oracle's atlas log into
# reference/golden/ui/settings-iso/1080, for crates/osu-lazer/tests/it/settings_pixels.rs.
# Run from the repo root after building the oracle:  cd tools/lazer-oracle && ../../.tools/dotnet/dotnet.exe build LazerOracle.csproj -c Release -o bin
set -e
export DOTNET_ROOT="${DOTNET_ROOT:-$PWD/.tools/dotnet}"
O=reference/golden/ui/settings-iso/1080
mkdir -p "$O"
ORACLE_ISOLATE=1 ORACLE_ATLAS_LOG="$O/atlas.jsonl" .tools/dotnet/dotnet.exe tools/lazer-oracle/bin/lazer-oracle.dll ui-tree settings --only-present --times 1500,3000 --size 1920x1080 --pixels -o "$O/settings.json"
