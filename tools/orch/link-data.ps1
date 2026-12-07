# Gives a helper's fresh worktree the data git does not hold, so its tests can run.
# Usage (from anywhere):  powershell -NoProfile -File tools/orch/link-data.ps1 <worktree path>
#
# Big read-only folders become directory junctions to the main checkout. Golden answer files are copied, not linked, so a
# helper can never change main's copies. Remove a worktree only with tools/orch/remove-helper.ps1: deleting through a junction
# deletes the real folder in main.
param([Parameter(Mandatory)] [string] $Worktree)
$ErrorActionPreference = 'Stop'
$main = (Resolve-Path "$PSScriptRoot\..\..").Path
$wt = (Resolve-Path $Worktree).Path
if ($wt -eq $main) { throw "that is the main checkout, not a worktree" }

$links = '.assets', '.tools', 'reference\maps', 'reference\library', 'reference\test-sets', 'reference\upstream', 'reference\golden\ui', 'reference\golden\ui-framework'
foreach ($rel in $links) {
    $src = Join-Path $main $rel
    $dst = Join-Path $wt $rel
    if (-not (Test-Path $src)) { "skip (not in main): $rel"; continue }
    if (Test-Path $dst) { "exists: $rel"; continue }
    New-Item -ItemType Directory -Force (Split-Path $dst) | Out-Null
    New-Item -ItemType Junction -Path $dst -Target $src | Out-Null
    "linked: $rel"
}

$golden = Join-Path $main 'reference\golden'
$wg = Join-Path $wt 'reference\golden'
New-Item -ItemType Directory -Force $wg | Out-Null
$n = 0
Get-ChildItem $golden -File | Where-Object { $_.Extension -in '.json', '.osr' } | ForEach-Object { Copy-Item $_.FullName $wg -Force; $n++ }
"copied: $n golden files"
# Every other golden folder (mod-select-search, mod-select-dropdown, ...) is copied too; ui and ui-framework are linked above.
Get-ChildItem $golden -Directory | Where-Object { $_.Name -notin 'ui', 'ui-framework' } | ForEach-Object {
    Copy-Item $_.FullName $wg -Recurse -Force; "copied: reference\golden\$($_.Name)"
}
