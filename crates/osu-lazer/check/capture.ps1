# Captures lazer's Player (Argon skin, autoplay, linear.osu) with pixels for the hit circle check, at two viewports, into
# reference/golden/ui/circle (first run) and reference/golden/ui/circle/run2 (second run, for the identity check).
# Run from the repo root:  powershell -File crates/osu-lazer/check/capture.ps1 [<dotnet root>]
# Then:  python -I tools/ui-compare/ui_compare.py dirs reference/golden/ui/circle reference/golden/ui/circle/run2   (only json/png of both)
param([string]$DotnetRoot = "C:/Users/nevi/Documents/osu-rs/.tools/dotnet")
$env:DOTNET_ROOT = $DotnetRoot
$oracle = "tools/lazer-oracle/bin/lazer-oracle.exe"
$sets = @(
    @{ name = "player-argon"; times = "3000,6000,10000" },
    # more times that show a circle being hit and fading out, and the approach circle ending (autoplay hits every circle)
    @{ name = "player-argon-hit"; times = "6500,6700,6900,7300" }
)
foreach ($folder in @("reference/golden/ui/circle", "reference/golden/ui/circle/run2")) {
    New-Item -ItemType Directory -Force $folder | Out-Null
    foreach ($s in $sets) {
        foreach ($size in @(@("1080", "1920x1080"), @("720", "1280x720"))) {
            $out = "$folder/$($s.name)-$($size[0]).json"
            if (Test-Path $out) { continue }
            & $oracle ui-tree player --map reference/maps/linear.osu --only-present --skin argon --times $s.times --size $size[1] --pixels -o $out 2>&1 | Select-Object -Last 2
        }
    }
}
