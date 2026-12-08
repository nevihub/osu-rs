# Removes a finished helper's worktree, its branch and its build folder without touching the main checkout's data.
# Usage:  powershell -NoProfile -File tools/orch/remove-helper.ps1 <worktree path> [<build folder, e.g. V:\cargo-target\osu-rs-w1>]
#
# The worktree holds junctions into main (tools/orch/link-data.ps1). A recursive delete would follow them and destroy main's
# reference data, so every junction is unlinked on its own first. Afterwards the script checks main's maps and golden counts.
param([Parameter(Mandatory)] [string] $Worktree, [string] $BuildDir)
$ErrorActionPreference = 'Stop'
$main = (Resolve-Path "$PSScriptRoot\..\..").Path
$wt = (Resolve-Path $Worktree).Path
if ($wt -eq $main) { throw "that is the main checkout, not a worktree" }
$roots = (Join-Path $main '.claude\worktrees'), (Join-Path $env:USERPROFILE '.t3\worktrees\osu-rs')   # Agent tool and T3 delegate_task worktrees
if (-not ($roots | Where-Object { $wt.StartsWith($_) })) { throw "not a helper worktree: $wt" }

$mapsBefore = (Get-ChildItem "$main\reference\maps").Count
$goldenBefore = (Get-ChildItem "$main\reference\golden" -Filter *.json).Count

Get-ChildItem $wt -Recurse -Force -Attributes ReparsePoint -ErrorAction SilentlyContinue | ForEach-Object {
    (Get-Item $_.FullName -Force).Delete()   # removes the link only, never its target
}
$branch = (git -C $wt branch --show-current)
git -C $main worktree remove -f -f $wt 2>&1 | Out-Host
if (Test-Path $wt) { "note: the empty folder is still locked by a process; it holds no data and can go later" }
if ($branch) { git -C $main branch -D $branch 2>&1 | Out-Host }
if ($BuildDir) {
    if ($BuildDir -notmatch 'cargo-target\\osu-rs-w[1-6]$') { throw "refusing to delete ${BuildDir}: only V:\cargo-target\osu-rs-w1..w6" }
    Remove-Item -Recurse -Force $BuildDir -ErrorAction SilentlyContinue
    "build folder gone: " + -not (Test-Path $BuildDir)
}

$maps = (Get-ChildItem "$main\reference\maps").Count
$golden = (Get-ChildItem "$main\reference\golden" -Filter *.json).Count
"maps: $maps (was $mapsBefore), golden json: $golden (was $goldenBefore)"
if ($maps -ne $mapsBefore -or $golden -ne $goldenBefore) { throw "main's reference data changed: stop and check" }
