# Removes a finished helper's worktree, its branch and its build folder without touching the main checkout's data.
# Usage:  powershell -NoProfile -File tools/orch/remove-helper.ps1 <worktree path> [<build folder, e.g. V:\cargo-target\osu-rs-w1>] [-AllowUnmergedBranch]
#
# The worktree holds junctions into main (tools/orch/link-data.ps1). A recursive delete would follow them and destroy main's
# reference data, so every junction is unlinked on its own first (a link is never descended into). Afterwards the script checks main's maps and golden counts.
#
# Everything is validated before anything is removed: the resolved worktree must be a registered helper worktree of this
# checkout, clean (no tracked or untracked changes), on the branch recorded for it, and the build folder (if given) must
# resolve to an allowed osu-rs-w1..w6 folder. If the branch is not an ancestor of this checkout's HEAD, cleanup stops
# before any mutation and preserves the worktree and branch; pass -AllowUnmergedBranch only after your bookkeeping
# confirms the work landed (merge-helper.sh squash-merges, so a finished helper branch is normally not an ancestor).
param([Parameter(Mandatory)] [string] $Worktree, [string] $BuildDir, [switch] $AllowUnmergedBranch)
$ErrorActionPreference = 'Stop'

function Normalize-FullPath([string] $Path) {
    $full = [IO.Path]::GetFullPath($Path)
    if ($full.Length -gt 3) { $full = $full.TrimEnd('\') }
    return $full
}

function Resolve-ExistingOrLexical([string] $Path) {
    if (Test-Path -LiteralPath $Path) { return Normalize-FullPath (Resolve-Path -LiteralPath $Path).Path }
    return Normalize-FullPath $Path
}

function Test-SameOrUnder([string] $Candidate, [string] $Root) {
    return ($Candidate -eq $Root -or $Candidate.StartsWith($Root + '\', [StringComparison]::OrdinalIgnoreCase))
}

function Invoke-GitCapture {
    param([Parameter(ValueFromRemainingArguments = $true)] [string[]] $GitArgs)
    $prev = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        $output = & git @GitArgs 2>&1
        $code = $LASTEXITCODE
    } finally { $ErrorActionPreference = $prev }
    return [PSCustomObject]@{ Output = @($output); Code = $code }
}

# Unlinks every reparse point under $RootPath without descending into any of them: a junction is removed as a
# link only, its target's bytes are never touched.
function Remove-ReparsePointsOnly([string] $RootPath) {
    $stack = New-Object System.Collections.Generic.Stack[string]
    $stack.Push($RootPath)
    while ($stack.Count -gt 0) {
        $dir = $stack.Pop()
        try { $entries = [IO.Directory]::GetFileSystemEntries($dir) }
        catch { throw "could not scan '$dir' while unlinking: $($_.Exception.Message)" }
        foreach ($entry in $entries) {
            $attrs = [IO.File]::GetAttributes($entry)
            try {
                if ($attrs -band [IO.FileAttributes]::ReparsePoint) {
                    if ($attrs -band [IO.FileAttributes]::Directory) { [IO.Directory]::Delete($entry, $false) }
                    else { [IO.File]::Delete($entry) }
                } elseif ($attrs -band [IO.FileAttributes]::Directory) { $stack.Push($entry) }
            } catch { throw "could not unlink '$entry': $($_.Exception.Message)" }
        }
    }
}

function Get-TopLevelCount([string] $Dir) {
    if (-not (Test-Path -LiteralPath $Dir -PathType Container)) { return 0 }
    return @(Get-ChildItem -LiteralPath $Dir -Force).Count
}

function Get-GoldenJsonCount([string] $Dir) {
    if (-not (Test-Path -LiteralPath $Dir -PathType Container)) { return 0 }
    return @(Get-ChildItem -LiteralPath $Dir -Filter *.json -Force).Count
}

$main = Normalize-FullPath (Resolve-Path "$PSScriptRoot\..\..").Path
$wt = Normalize-FullPath (Resolve-Path $Worktree).Path

# --- Validate the resolved worktree path (no mutation yet) ---
if ($wt -eq $main -or (Test-SameOrUnder $main $wt)) { throw "refusing: '$wt' is the main checkout or contains it" }
$roots = @(
    (Normalize-FullPath (Join-Path $main '.claude\worktrees')),
    (Normalize-FullPath (Join-Path (Join-Path $env:USERPROFILE '.t3\worktrees') 'osu-rs'))
)
$underRoot = $false
foreach ($root in $roots) { if (Test-SameOrUnder $wt $root -and $wt -ne $root) { $underRoot = $true } }
if (-not $underRoot) { throw "not a helper worktree under $($roots -join ' or '): $wt" }
$wtItem = Get-Item -LiteralPath $wt -Force
if ($wtItem.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw "refusing: the worktree path itself is a link: $wt" }

# --- Validate registered worktree, its branch and ref ---
$list = Invoke-GitCapture -C $main worktree list --porcelain
if ($list.Code -ne 0) { throw "git worktree list failed:`n$($list.Output -join "`n")" }
$entries = New-Object System.Collections.Generic.List[object]
$current = $null
foreach ($line in @($list.Output + '')) {
    $s = [string] $line
    if ($s -eq '') {
        if ($null -ne $current) { $entries.Add([PSCustomObject] $current) }
        $current = @{ Path = $null; Head = $null; Branch = $null }
        continue
    }
    if ($null -eq $current) { $current = @{ Path = $null; Head = $null; Branch = $null } }
    if ($s.StartsWith('worktree ')) { $current.Path = Normalize-FullPath $s.Substring('worktree '.Length) }
    elseif ($s.StartsWith('HEAD ')) { $current.Head = $s.Substring('HEAD '.Length).Trim() }
    elseif ($s.StartsWith('branch refs/heads/')) { $current.Branch = $s.Substring('branch refs/heads/'.Length) }
}
$entry = @($entries | Where-Object { $_.Path -eq $wt }) | Select-Object -First 1
if (-not $entry) { throw "not a registered git worktree of $main : $wt" }
$mainEntry = @($entries | Where-Object { $_.Path -eq $main }) | Select-Object -First 1
if (-not $mainEntry -or -not $mainEntry.Head) { throw "could not find the main checkout in git worktree list: $main" }
$branch = $entry.Branch
if (-not $branch) { throw "the worktree is on a detached HEAD ($($entry.Head)); refusing to remove it and lose that commit - put it on a branch first" }
$branchUsers = @($entries | Where-Object { $_.Branch -eq $branch })
if ($branchUsers.Count -ne 1) { throw "branch '$branch' is recorded for $($branchUsers.Count) worktrees; refusing to guess" }
$tip = Invoke-GitCapture -C $main rev-parse --verify ('refs/heads/' + $branch + '^{commit}')
if ($tip.Code -ne 0) { throw "could not resolve branch '$branch':`n$($tip.Output -join "`n")" }
$branchTip = ([string] @($tip.Output)[0]).Trim()
if ($branchTip -ne $entry.Head) { throw "branch '$branch' tip $branchTip does not match the worktree HEAD $($entry.Head); refusing (something moved)" }

# --- Validate cleanliness and merge state ---
$status = Invoke-GitCapture -C $wt status --porcelain --untracked-files=all
if ($status.Code -ne 0) { throw "git status failed in $wt :`n$($status.Output -join "`n")" }
if ($status.Output.Count -gt 0) { throw "worktree is not clean; refusing before removing anything:`n$($status.Output -join "`n")" }
$merged = Invoke-GitCapture -C $main merge-base --is-ancestor $branchTip $mainEntry.Head
if ($merged.Code -gt 1) { throw "git merge-base failed:`n$($merged.Output -join "`n")" }
$isMerged = ($merged.Code -eq 0)
if (-not $isMerged -and -not $AllowUnmergedBranch) {
    throw "branch '$branch' ($branchTip) is not an ancestor of HEAD ($($mainEntry.Head)); worktree and branch are preserved. Re-run with -AllowUnmergedBranch only after confirming the work is booked in (e.g. squash-merged)."
}

# --- Validate the build folder (still before any mutation) ---
$buildResolved = $null
$buildExisted = $false
if ($BuildDir) {
    $buildResolved = Normalize-FullPath $BuildDir
    $parent = Split-Path $buildResolved -Parent
    $isProd = ($buildResolved -match '^[Vv]:\\cargo-target\\osu-rs-w[1-6]$')
    if (-not $isProd) {
        throw "refusing to delete build folder '${BuildDir}' (resolved: $buildResolved): only V:\cargo-target\osu-rs-w1..w6"
    }
    if ((Test-SameOrUnder $buildResolved $main) -or (Test-SameOrUnder $buildResolved $wt) -or (Test-SameOrUnder $main $buildResolved) -or (Test-SameOrUnder $wt $buildResolved)) {
        throw "refusing: build folder overlaps the main checkout or the worktree: $buildResolved"
    }
    $buildItem = Get-Item -LiteralPath $buildResolved -Force -ErrorAction SilentlyContinue
    if ($null -ne $buildItem) {
        $buildExisted = $true
        if (-not $buildItem.PSIsContainer) { throw "refusing: build path is a file, not a folder: $buildResolved" }
        if ($buildItem.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw "refusing: build path itself is a link: $buildResolved" }
    }
    if ($parent -and (Test-Path -LiteralPath $parent)) {
        $parentItem = Get-Item -LiteralPath $parent -Force
        if ($parentItem.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw "refusing: build folder's parent is a link: $parent" }
    }
}

$mapsBefore = Get-TopLevelCount (Join-Path $main 'reference\maps')
$goldenBefore = Get-GoldenJsonCount (Join-Path $main 'reference\golden')
"removing worktree $wt (branch $branch $branchTip, merged into HEAD: $isMerged)"

# --- Mutations start here; each native step stops loudly on failure ---
Remove-ReparsePointsOnly $wt

$removed = Invoke-GitCapture -C $main worktree remove -f $wt
if ($removed.Output.Count -gt 0) { $removed.Output | Out-Host }
if ($removed.Code -ne 0) { throw "git worktree remove failed for $wt (branch '$branch' and build folder preserved):`n$($removed.Output -join "`n")" }
if (Test-Path -LiteralPath $wt) {
    $left = @(Get-ChildItem -LiteralPath $wt -Force -ErrorAction SilentlyContinue)
    if ($left.Count -gt 0) { throw "the worktree folder is still there and not empty: $wt (branch '$branch' preserved for you to check)" }
    "note: the empty folder is still locked by a process; it holds no data and can go later"
}

$branchArgs = if ($isMerged) { @('-d', $branch) } else { @('-D', $branch) }
$deleted = Invoke-GitCapture -C $main branch @branchArgs
if ($deleted.Output.Count -gt 0) { $deleted.Output | Out-Host }
if ($deleted.Code -ne 0) { throw "worktree removed but deleting branch '$branch' (tip $branchTip) failed (build folder preserved):`n$($deleted.Output -join "`n")" }
"branch gone: $branch"

if ($buildResolved) {
    if ($buildExisted) {
        Remove-ReparsePointsOnly $buildResolved
        Remove-Item -LiteralPath $buildResolved -Recurse -Force
        if (Test-Path -LiteralPath $buildResolved) { throw "build folder still exists after deletion: $buildResolved" }
        "build folder gone: $buildResolved"
    } else {
        "build folder already absent: $buildResolved"
    }
}

$maps = Get-TopLevelCount (Join-Path $main 'reference\maps')
$golden = Get-GoldenJsonCount (Join-Path $main 'reference\golden')
"maps: $maps (was $mapsBefore), golden json: $golden (was $goldenBefore)"
if ($maps -ne $mapsBefore -or $golden -ne $goldenBefore) { throw "main's reference data changed: stop and check" }
