# Gives a helper's fresh worktree the data git does not hold, so its tests can run.
# Usage (from anywhere):  powershell -NoProfile -File tools/orch/link-data.ps1 <worktree path>
#
# Share large read-only inputs. Each worktree gets private copies of the oracle output in reference\golden.
# Re-run this script to migrate a worktree set up by the old version before its next capture.
# Remove a worktree only with tools/orch/remove-helper.ps1: deleting through a junction deletes the real folder in main.
#
# Required inputs (a missing one fails before anything is created): reference\maps, reference\upstream and
# reference\golden. Optional inputs (skipped with a message when main does not have them): .assets, .tools,
# reference\library and reference\test-sets.
#
# An existing junction is trusted only when it points at exactly the expected folder in main; a wrong target, or a
# regular file/folder where a junction belongs, stops the run untouched. Private golden copies are refreshed only
# when known untouched: the .worktree-copy.json marker (format 2) records the SHA-256 of every copy this script
# made. A copy whose bytes differ from that record is a local capture and is preserved, as is every copy left by
# the old '{}' marker (or no marker), whose provenance is ambiguous: those are listed under "ambiguous" in the new
# marker and are never overwritten or deleted by a refresh. A known-untouched copy whose file has vanished from
# main is removed, so stale evidence cannot linger.
param([Parameter(Mandatory)] [string] $Worktree)
$ErrorActionPreference = 'Stop'

function Normalize-FullPath([string] $Path) {
    $full = [IO.Path]::GetFullPath($Path)
    if ($full.Length -gt 3) { $full = $full.TrimEnd('\') }
    return $full
}

function Get-LinkTargetPath([string] $Path) {
    $item = Get-Item -LiteralPath $Path -Force
    $target = $null
    if ($item.PSObject.Properties['LinkTarget'] -and $item.LinkTarget) { $target = @($item.LinkTarget)[0] }
    elseif ($item.PSObject.Properties['Target'] -and $item.Target) { $target = @($item.Target)[0] }
    if (-not $target) { return $null }
    if (-not [IO.Path]::IsPathRooted([string] $target)) { $target = Join-Path (Split-Path $Path) ([string] $target) }
    return (Normalize-FullPath ([string] $target))
}

function Test-Reparse([string] $Path) {
    $item = Get-Item -LiteralPath $Path -Force -ErrorAction SilentlyContinue
    return ($null -ne $item -and (($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0))
}

function Get-RelKey([string] $FullPath, [string] $BasePath) {
    return $FullPath.Substring($BasePath.Length + 1).Replace('\', '/').ToLowerInvariant()
}

function Get-Sha256Lower([string] $Path) {
    return (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
}

# Copies $Src onto $Dst by replacing the directory entry, so a hard link to main's file (the old shared setup)
# keeps its old bytes instead of being written through.
function Replace-Copy([string] $Src, [string] $Dst) {
    $temp = Join-Path (Split-Path $Dst) ([IO.Path]::GetRandomFileName())
    try {
        Copy-Item -LiteralPath $Src -Destination $temp
        (Get-Item -LiteralPath $temp -Force).IsReadOnly = $false
        (Get-Item -LiteralPath $Dst -Force).IsReadOnly = $false
        [IO.File]::Replace($temp, $Dst, [NullString]::Value, $true)
    } finally {
        if (Test-Path -LiteralPath $temp) { Remove-Item -LiteralPath $temp -Force }
    }
}

# Walks a real directory tree without descending into links. Returns reparse points found (links are not followed).
function Get-ReparsePoints([string] $RootPath) {
    $found = New-Object System.Collections.Generic.List[string]
    $stack = New-Object System.Collections.Generic.Stack[string]
    $stack.Push($RootPath)
    while ($stack.Count -gt 0) {
        $dir = $stack.Pop()
        foreach ($entry in [IO.Directory]::GetFileSystemEntries($dir)) {
            $attrs = [IO.File]::GetAttributes($entry)
            if ($attrs -band [IO.FileAttributes]::ReparsePoint) { $found.Add($entry) }
            elseif ($attrs -band [IO.FileAttributes]::Directory) { $stack.Push($entry) }
        }
    }
    return ,@($found.ToArray())
}

$main = Normalize-FullPath (Resolve-Path "$PSScriptRoot\..\..").Path
$wt = Normalize-FullPath (Resolve-Path $Worktree).Path
if ($wt -eq $main) { throw "that is the main checkout, not a worktree" }

$reference = Join-Path $wt 'reference'
if (Test-Reparse $reference) {
    throw "The worktree's reference folder must be a local directory: $reference"
}

$linkSpecs = @(
    @{ Rel = '.assets'; Required = $false }
    @{ Rel = '.tools'; Required = $false }
    @{ Rel = 'reference\maps'; Required = $true }
    @{ Rel = 'reference\library'; Required = $false }
    @{ Rel = 'reference\test-sets'; Required = $false }
    @{ Rel = 'reference\upstream'; Required = $true }
)
$goldenSrc = Join-Path $main 'reference\golden'
$goldenDst = Join-Path $wt 'reference\golden'

# Preflight: fail on missing required inputs, wrong junction targets and shadow copies before creating anything.
$problems = New-Object System.Collections.Generic.List[string]
foreach ($spec in $linkSpecs) {
    $src = Join-Path $main $spec.Rel
    $dst = Join-Path $wt $spec.Rel
    if (-not (Test-Path -LiteralPath $src -PathType Container)) {
        if ($spec.Required) { $problems.Add("required input is missing in main: $($spec.Rel)") }
        continue
    }
    $dstItem = Get-Item -LiteralPath $dst -Force -ErrorAction SilentlyContinue
    if ($null -eq $dstItem) { continue }
    if ($dstItem.Attributes -band [IO.FileAttributes]::ReparsePoint) {
        $target = Get-LinkTargetPath $dst
        if (-not $target -or $target -ne (Normalize-FullPath $src)) {
            $problems.Add("junction $($spec.Rel) points to '$target', expected '$src' (remove the link only, never its target, then re-run)")
        }
    } else {
        $problems.Add("$($spec.Rel) exists in the worktree as a regular file/folder, not the expected junction to '$src' (move it aside, then re-run)")
    }
}
if (-not (Test-Path -LiteralPath $goldenSrc -PathType Container)) {
    $problems.Add("required input is missing in main: reference\golden")
} elseif (Test-Reparse $goldenDst) {
    $target = Get-LinkTargetPath $goldenDst
    if (-not $target -or $target -ne (Normalize-FullPath $goldenSrc)) {
        $problems.Add("junction reference\golden points to '$target', expected '$goldenSrc' (remove the link only, never its target, then re-run)")
    }
}
if ($problems.Count -gt 0) { throw ($problems -join "`n") }

foreach ($spec in $linkSpecs) {
    $src = Join-Path $main $spec.Rel
    $dst = Join-Path $wt $spec.Rel
    if (-not (Test-Path -LiteralPath $src -PathType Container)) { "skip (optional, not in main): $($spec.Rel)"; continue }
    if (Get-Item -LiteralPath $dst -Force -ErrorAction SilentlyContinue) { "exists (validated): $($spec.Rel)"; continue }
    New-Item -ItemType Directory -Force (Split-Path $dst) | Out-Null
    New-Item -ItemType Junction -Path $dst -Target $src | Out-Null
    "linked: $($spec.Rel)"
}

$marker = Join-Path $goldenDst '.worktree-copy.json'

# Unlink the old top-level golden junction (validated above) without traversing its target, then any nested
# directory junctions into main's golden tree. A nested link pointing anywhere else stops the run: its target is
# never deleted, only a link into main's golden tree is unlinked (that migration is the old shared setup).
if (Test-Reparse $goldenDst) { (Get-Item -LiteralPath $goldenDst -Force).Delete() }
New-Item -ItemType Directory -Force -Path $goldenDst | Out-Null
$nestedLinks = Get-ReparsePoints $goldenDst
foreach ($link in $nestedLinks) {
    $item = Get-Item -LiteralPath $link -Force
    if (-not $item.PSIsContainer) { throw "Move the linked golden file aside: $link" }
    $target = Get-LinkTargetPath $link
    $goldenNorm = Normalize-FullPath $goldenSrc
    if (-not $target -or -not ($target -eq $goldenNorm -or $target.StartsWith($goldenNorm + '\', [StringComparison]::OrdinalIgnoreCase))) {
        throw "nested link in the worktree's golden folder points outside main's golden folder: $link -> '$target' (remove the link only, then re-run)"
    }
}
foreach ($link in $nestedLinks) { (Get-Item -LiteralPath $link -Force).Delete() }

$trackedOut = @(git -C $wt ls-files -- reference/golden)
if ($LASTEXITCODE -ne 0) { throw "Could not list tracked golden files in $wt" }
$tracked = New-Object 'System.Collections.Generic.HashSet[string]' ([StringComparer]::OrdinalIgnoreCase)
foreach ($t in $trackedOut) {
    $rel = ([string] $t).Replace('\', '/')
    if ($rel.StartsWith('reference/golden/')) { $tracked.Add($rel.Substring('reference/golden/'.Length).ToLowerInvariant()) | Out-Null }
}

$markerKey = '.worktree-copy.json'
$snapshot = @{}          # rel (lowercase, '/') -> full path, for pre-existing regular files (marker excluded)
foreach ($file in (Get-ChildItem -LiteralPath $goldenDst -File -Force -Recurse)) {
    $key = Get-RelKey $file.FullName $goldenDst
    if ($key -eq $markerKey) { continue }
    $snapshot[$key] = $file.FullName
}

# Read the copy marker. Format 2 records SHA-256 hashes of copies this script made. Anything else (no marker, an
# empty file, the old '{}') is legacy: existing copies have ambiguous provenance and must be preserved as-is.
$copyMap = @{}
$ambiguous = New-Object 'System.Collections.Generic.HashSet[string]' ([StringComparer]::OrdinalIgnoreCase)
$isLegacy = $true
if (Test-Path -LiteralPath $marker -PathType Leaf) {
    $raw = Get-Content -LiteralPath $marker -Raw
    if (-not [string]::IsNullOrWhiteSpace($raw)) {
        try { $parsed = $raw | ConvertFrom-Json } catch { throw "The worktree-copy marker $marker is not valid JSON; refusing to guess private-copy provenance: $($_.Exception.Message)" }
        $props = @($parsed.PSObject.Properties)
        if ($props.Count -gt 0 -and $parsed.PSObject.Properties['version'] -and [int]$parsed.version -eq 2) {
            $isLegacy = $false
            if ($parsed.PSObject.Properties['copied'] -and $parsed.copied) {
                foreach ($p in @($parsed.copied.PSObject.Properties)) {
                    if ($p.Value) { $copyMap[([string] $p.Name).Replace('\', '/').ToLowerInvariant()] = ([string] $p.Value).ToLowerInvariant() }
                    else { $ambiguous.Add(([string] $p.Name).Replace('\', '/').ToLowerInvariant()) | Out-Null }
                }
            }
            if ($parsed.PSObject.Properties['ambiguous'] -and $parsed.ambiguous) {
                foreach ($a in @($parsed.ambiguous)) { $ambiguous.Add(([string] $a).Replace('\', '/').ToLowerInvariant()) | Out-Null }
            }
        } elseif ($props.Count -eq 0) {
            $isLegacy = $true   # the old empty '{}' marker
        } else {
            throw "The worktree-copy marker $marker has an unknown format; refusing to guess private-copy provenance"
        }
    }
}

if ($isLegacy) {
    # Old setup: break any sharing with main's files in place (bytes unchanged), then treat every existing
    # untracked copy as ambiguous: it may be a worker capture, so a refresh must never overwrite it.
    foreach ($key in @($snapshot.Keys)) {
        if ($tracked.Contains($key)) { continue }
        $ambiguous.Add($key) | Out-Null
        Replace-Copy $snapshot[$key] $snapshot[$key]
    }
} else {
    foreach ($key in @($snapshot.Keys)) {
        if ($tracked.Contains($key) -or $copyMap.ContainsKey($key) -or $ambiguous.Contains($key)) { continue }
        $ambiguous.Add($key) | Out-Null   # appeared without this script copying it: unknown provenance, preserve
    }
    foreach ($key in @($copyMap.Keys)) { if ($ambiguous.Contains($key)) { $copyMap.Remove($key) } }
}

$srcLinks = Get-ReparsePoints $goldenSrc
if ($srcLinks.Count -gt 0) { throw "main's golden folder contains a link; resolve it manually first: $($srcLinks[0])" }

$srcFiles = @(Get-ChildItem -LiteralPath $goldenSrc -File -Force -Recurse)
$srcKeys = New-Object 'System.Collections.Generic.HashSet[string]' ([StringComparer]::OrdinalIgnoreCase)
foreach ($source in $srcFiles) { $srcKeys.Add((Get-RelKey $source.FullName $goldenSrc)) | Out-Null }

$added = 0; $refreshed = 0; $unchanged = 0; $preservedModified = 0; $preservedAmbiguous = 0
foreach ($source in $srcFiles) {
    $key = Get-RelKey $source.FullName $goldenSrc
    if ($key -eq $markerKey -or $tracked.Contains($key)) { continue }   # git owns tracked files; the marker is ours
    $dst = Join-Path $goldenDst $source.FullName.Substring($goldenSrc.Length + 1)
    $dstItem = Get-Item -LiteralPath $dst -Force -ErrorAction SilentlyContinue
    if ($null -ne $dstItem -and $dstItem.PSIsContainer) { throw "expected a file in the worktree's golden folder, found a folder: $dst" }
    if ($null -eq $dstItem) {
        New-Item -ItemType Directory -Force -Path (Split-Path $dst) | Out-Null
        Copy-Item -LiteralPath $source.FullName -Destination $dst
        (Get-Item -LiteralPath $dst -Force).IsReadOnly = $false
        $copyMap[$key] = Get-Sha256Lower $source.FullName
        $ambiguous.Remove($key) | Out-Null
        $added++
        continue
    }
    if ($ambiguous.Contains($key)) { $preservedAmbiguous++; continue }
    if (-not $copyMap.ContainsKey($key)) { $preservedAmbiguous++; continue }
    $dstHash = Get-Sha256Lower $dst
    if ($dstHash -ne $copyMap[$key]) { $preservedModified++; continue }   # locally changed since we copied it: keep
    $srcHash = Get-Sha256Lower $source.FullName
    if ($srcHash -eq $dstHash) { $unchanged++; continue }
    Replace-Copy $source.FullName $dst
    $copyMap[$key] = $srcHash
    $refreshed++
}

# Stale private files: a known-untouched copy whose source vanished from main is removed. Anything locally
# changed (or ambiguous) is preserved under its old name.
$staleRemoved = 0; $preservedStale = 0
foreach ($key in @($copyMap.Keys)) {
    if ($srcKeys.Contains($key)) { continue }
    if ($tracked.Contains($key)) { $copyMap.Remove($key); continue }
    $dst = Join-Path $goldenDst ($key.Replace('/', '\'))
    if (-not (Test-Path -LiteralPath $dst -PathType Leaf)) { $copyMap.Remove($key); continue }
    if ((Get-Sha256Lower $dst) -ne $copyMap[$key]) { $preservedStale++; continue }
    (Get-Item -LiteralPath $dst -Force).IsReadOnly = $false
    Remove-Item -LiteralPath $dst -Force
    $copyMap.Remove($key)
    $staleRemoved++
    $parent = Split-Path $dst
    while ($parent -ne $goldenDst -and (Test-Path -LiteralPath $parent) -and @(Get-ChildItem -LiteralPath $parent -Force).Count -eq 0) {
        Remove-Item -LiteralPath $parent -Force
        $parent = Split-Path $parent
    }
}
foreach ($key in @($ambiguous)) {
    if ($tracked.Contains($key) -or -not (Test-Path -LiteralPath (Join-Path $goldenDst ($key.Replace('/', '\'))) -PathType Leaf)) {
        $ambiguous.Remove($key) | Out-Null
    }
}

$copiedSorted = [ordered] @{}
foreach ($k in @($copyMap.Keys | Sort-Object)) { $copiedSorted[$k] = $copyMap[$k] }
$markerData = [ordered]@{
    version   = 2
    copied    = $copiedSorted
    ambiguous = @(@($ambiguous) | Sort-Object)
}
($markerData | ConvertTo-Json -Depth 4) | Set-Content -LiteralPath $marker

"golden: $added private copies added, $refreshed refreshed, $unchanged unchanged, $staleRemoved stale untouched removed; preserved: $preservedModified modified, $preservedAmbiguous ambiguous (overlaps main), $preservedStale modified stale"
if ($ambiguous.Count -gt 0) { "golden preserved (ambiguous provenance, never auto-refreshed): $($ambiguous.Count) file(s) listed in .worktree-copy.json" }
