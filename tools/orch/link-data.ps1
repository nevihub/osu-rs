# Gives a helper's fresh worktree the data git does not hold, so its tests can run.
# Usage (from anywhere):  powershell -NoProfile -File tools/orch/link-data.ps1 <worktree path>
#
# Share large read-only inputs. Each worktree gets private copies of the oracle output in reference\golden.
# Re-run this script to migrate a worktree set up by the old version before its next capture.
# Remove a worktree only with tools/orch/remove-helper.ps1: deleting through a junction deletes the real folder in main.
param([Parameter(Mandatory)] [string] $Worktree)
$ErrorActionPreference = 'Stop'
$main = (Resolve-Path "$PSScriptRoot\..\..").Path
$wt = (Resolve-Path $Worktree).Path
if ($wt -eq $main) { throw "that is the main checkout, not a worktree" }

$reference = Join-Path $wt 'reference'
if ((Get-Item -LiteralPath $reference -Force -ErrorAction SilentlyContinue).Attributes -band [IO.FileAttributes]::ReparsePoint) {
    throw "The worktree's reference folder must be a local directory: $reference"
}

$links = '.assets', '.tools', 'reference\maps', 'reference\library', 'reference\test-sets', 'reference\upstream'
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
$marker = Join-Path $wg '.worktree-copy.json'
if (-not (Test-Path -LiteralPath $golden)) { "skip (not in main): reference\golden"; return }

# Unlink old directory junctions without traversing their targets.
if ((Get-Item -LiteralPath $wg -Force -ErrorAction SilentlyContinue).Attributes -band [IO.FileAttributes]::ReparsePoint) {
    (Get-Item -LiteralPath $wg -Force).Delete()
}
New-Item -ItemType Directory -Force -Path $wg | Out-Null
$links = Get-ChildItem -LiteralPath $wg -Directory -Force -Recurse -Attributes ReparsePoint |
    Sort-Object { $_.FullName.Length }
foreach ($link in $links) {
    $item = Get-Item -LiteralPath $link.FullName -Force -ErrorAction SilentlyContinue
    if ($item -and ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        $item.Delete()
    }
}
$linkedFile = Get-ChildItem -LiteralPath $wg -File -Force -Recurse -Attributes ReparsePoint | Select-Object -First 1
if ($linkedFile) { throw "Move the linked golden file aside: $($linkedFile.FullName)" }

if (-not (Test-Path -LiteralPath $marker -PathType Leaf)) {
    # The old setup may have shared any existing ignored file. Copy its current bytes to preserve worker captures,
    # even if main has since replaced or moved its own name for the same file. Git's tracked files are independent.
    $tracked = @(git -C $wt ls-files -- reference/golden)
    if ($LASTEXITCODE -ne 0) { throw "Could not list tracked golden files in $wt" }
    foreach ($file in (Get-ChildItem -LiteralPath $wg -File -Force -Recurse)) {
        $rel = $file.FullName.Substring($wg.Length + 1).Replace('\', '/')
        if ($tracked -contains "reference/golden/$rel") { continue }
        $temp = Join-Path $file.DirectoryName ([IO.Path]::GetRandomFileName())
        try {
            Copy-Item -LiteralPath $file.FullName -Destination $temp
            (Get-Item -LiteralPath $temp -Force).IsReadOnly = $false
            # Replacing the name keeps other hard links' bytes intact. Clearing the read-only flag is shared.
            $file.IsReadOnly = $false
            [IO.File]::Replace($temp, $file.FullName, [NullString]::Value, $true)
        } finally {
            if (Test-Path -LiteralPath $temp) { Remove-Item -LiteralPath $temp -Force }
        }
    }
}

$copied = 0
foreach ($source in (Get-ChildItem -LiteralPath $golden -File -Force -Recurse)) {
    $dst = Join-Path $wg $source.FullName.Substring($golden.Length + 1)
    if (Test-Path -LiteralPath $dst) { continue }
    New-Item -ItemType Directory -Force -Path (Split-Path $dst) | Out-Null
    Copy-Item -LiteralPath $source.FullName -Destination $dst
    (Get-Item -LiteralPath $dst -Force).IsReadOnly = $false
    $copied++
}
if (-not (Test-Path -LiteralPath $marker -PathType Leaf)) {
    Set-Content -LiteralPath $marker -Value '{}'
}
"golden: $copied private copies added"
