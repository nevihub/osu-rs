# Runs the hit circle checks at one viewport: our dump and PNGs (circle_check), the oracle dump pruned to the circle subtrees
# (subset.py), the tree compare (ui_compare.py tree) and the masked pixel compare (circle_pixels.py).
# From the repository root:  powershell -File crates/osu-lazer/check/run_circle_check.ps1 -Out <dir> [-Width 1920 -Height 1080]
# Needs the goldens of capture.ps1 in reference/golden/ui/circle, .assets/lazer, a GPU adapter, python with Pillow and numpy.
param(
    [Parameter(Mandatory = $true)][string]$Out,
    [int]$Width = 1920,
    [int]$Height = 1080,
    [string]$Golden = "reference/golden/ui/circle",
    [string]$TargetDir = "V:/cargo-target/osu-rs-w1"
)
$ErrorActionPreference = "Stop"
$env:CARGO_TARGET_DIR = $TargetDir
cargo run --release -p osu-lazer --example circle_check -- $Out $Width $Height --golden $Golden
$ok = $true
foreach ($set in "player-argon", "player-argon-hit") {
    $name = "$set-$Height"
    python -I crates/osu-lazer/check/subset.py "$Golden/$name.json" "$Out/golden-subset/$name.json"
    python -I tools/ui-compare/ui_compare.py tree "$Out/golden-subset/$name.json" "$Out/$name.json"
    if ($LASTEXITCODE -ne 0) { $ok = $false }
    python -I crates/osu-lazer/check/circle_pixels.py $Golden $Out $name
    if ($LASTEXITCODE -ne 0) { $ok = $false }
}
if ($ok) { "ALL PASS" } else { "SOME CHECKS FAILED"; exit 1 }
