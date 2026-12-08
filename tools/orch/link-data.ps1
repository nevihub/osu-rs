# Gives a helper's fresh worktree the data git does not hold, so its tests can run.
# Usage (from anywhere):  powershell -NoProfile -File tools/orch/link-data.ps1 <worktree path>
#
# Big read-only folders become directory junctions to the main checkout. Golden answer files become hard links (no disk
# space per helper; 51 copies once filled C:). Every linked golden is marked read-only, which marks main's file too: an
# oracle run that overwrites one fails loudly instead of changing main's copy. To write a new version, delete the file in the
# worktree first (that removes the link only), then run the oracle. In main, clear the flag (attrib -r) before regenerating.
# Remove a worktree only with tools/orch/remove-helper.ps1: deleting through a junction deletes the real folder in main.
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
$n = 0
# Every golden file except the linked ui and ui-framework folders; files git already checked out (SCHEMA.md, tracked .osr) stay.
Get-ChildItem $golden -File -Recurse | Where-Object {
    $rel = $_.FullName.Substring($golden.Length + 1)
    -not ($rel -like 'ui\*' -or $rel -like 'ui-framework\*') -and -not (Test-Path (Join-Path $wg $rel))
} | ForEach-Object {
    $rel = $_.FullName.Substring($golden.Length + 1)
    $dst = Join-Path $wg $rel
    New-Item -ItemType Directory -Force (Split-Path $dst) | Out-Null
    $_.IsReadOnly = $true
    New-Item -ItemType HardLink -Path $dst -Target $_.FullName | Out-Null
    $n++
}
"hard-linked (read-only): $n golden files"
