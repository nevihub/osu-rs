<#
Runs every benchmark scenario unattended (about 3 hours) from an administrator terminal, then draws the charts and prints
a one-screen summary. From the repo root, in PowerShell started with "Run as administrator":

    powershell -NoProfile -ExecutionPolicy Bypass -File tools\bench\run-all.ps1

PresentMon is started by the harness itself (this shell is elevated), so there is no scheduled task, no job queue and no
second privilege level. Details: tools/bench/README.md, "Run the benchmark".

Never edits stable's cfg. Stable is run only in the scenarios its current layout (read only) allows; the others run with
osu-rs and lazer and the summary says so.

  -Out           results folder (default D:/bench-out; no spaces, not inside the repo)
  -Rounds        rounds per scenario (default 9)
  -RamMap        path of RAMMap64.exe for the cold launch (default: looked for; -RamMap "" means none)
  -StableLayout  auto (default: read from stable's cfg) | exclusive | borderless | windowed | unknown
  -PlanOnly      print the plan and exit: no elevation needed, nothing is changed or started
  -SelfTestRemove <path>  a test hook: remove a folder under %TEMP% the way the old-install cleanup does, then exit
#>
[CmdletBinding()]
param(
    [string]$Out = 'D:/bench-out',
    [int]$Rounds = 9,
    [string]$RamMap,
    [ValidateSet('auto', 'exclusive', 'borderless', 'windowed', 'unknown')][string]$StableLayout = 'auto',
    [switch]$PlanOnly,
    [string]$SelfTestRemove
)
$ErrorActionPreference = 'Stop'
$Repo = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$Bench = Join-Path $Repo 'tools\bench\run_bench.py'
$Chart = Join-Path $Repo 'tools\readme\bench_chart.py'
$PresentMon = Join-Path $Repo '.tools\presentmon\PresentMon.exe'
$Lazer = 'V:\lazer-bench\pkg\lib\app\osu!.exe'
$Stable = 'C:\Games\osu!\osu!.exe'
$OldHome = 'C:\ProgramData\osu-rs-bench'
$OldTask = 'osu-rs-bench'

function Test-Admin {
    $p = New-Object Security.Principal.WindowsPrincipal([Security.Principal.WindowsIdentity]::GetCurrent())
    return $p.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
}

function Stop-Run([string]$Message) {
    [Console]::Error.WriteLine("run-all: $Message")
    exit 1
}

# Removes a folder tree without ever following a link: a junction or symlink is removed as the link itself
# (rmdir for a folder link), never its target's contents.
function Remove-NoFollow([string]$Path) {
    $item = Get-Item -LiteralPath $Path -Force -ErrorAction SilentlyContinue
    if (-not $item) { return }
    if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) {
        if ($item.PSIsContainer) { cmd /c rmdir "$Path" | Out-Null } else { Remove-Item -LiteralPath $Path -Force }
        return
    }
    if ($item.PSIsContainer) {
        foreach ($child in @(Get-ChildItem -LiteralPath $Path -Force)) { Remove-NoFollow $child.FullName }
        Remove-Item -LiteralPath $Path -Force
    } else {
        Remove-Item -LiteralPath $Path -Force
    }
}

if ($SelfTestRemove) {
    $full = [IO.Path]::GetFullPath($SelfTestRemove)
    $tmp = [IO.Path]::GetFullPath($env:TEMP)
    if (-not $full.StartsWith($tmp + '\', [StringComparison]::OrdinalIgnoreCase)) { Stop-Run "-SelfTestRemove works only under $tmp" }
    Remove-NoFollow $full
    exit 0
}

# ---- 1. elevation (a plan needs none)
if (-not $PlanOnly -and -not (Test-Admin)) {
    Stop-Run ("run this from an administrator terminal: Start, type powershell, right-click, Run as administrator, then`r`n" +
        "  cd $Repo`r`n  powershell -NoProfile -ExecutionPolicy Bypass -File tools\bench\run-all.ps1")
}
if ($Out -match '\s') { Stop-Run "-Out must not contain spaces (the cold-start command is passed through a shell): $Out" }
$Python = (Get-Command python -ErrorAction SilentlyContinue)
if (-not $Python) { Stop-Run 'python is not on PATH in this terminal' }
$env:PYTHONIOENCODING = 'utf-8'

# ---- 2. the plan
if ($StableLayout -eq 'auto') {
    $StableLayout = ((& python $Bench --print-stable-layout 2>&1 | ForEach-Object { "$_" }) | Select-Object -Last 1).Trim()
    if ($StableLayout -notin @('exclusive', 'borderless', 'windowed', 'unknown')) { $StableLayout = 'unknown' }
}
if (-not $PSBoundParameters.ContainsKey('RamMap')) {
    $cands = @()
    $cmd = Get-Command 'RAMMap64.exe' -ErrorAction SilentlyContinue
    if ($cmd) { $cands += $cmd.Source }
    $cands += @((Join-Path $Repo '.tools\RAMMap64.exe'), "$env:ProgramFiles\Sysinternals\RAMMap64.exe", 'C:\Sysinternals\RAMMap64.exe',
        "$env:ProgramFiles\RAMMap\RAMMap64.exe", "$env:USERPROFILE\Downloads\RAMMap\RAMMap64.exe")
    $RamMap = ($cands | Where-Object { $_ -and (Test-Path -LiteralPath $_ -PathType Leaf) } | Select-Object -First 1)
}
if ($RamMap -and -not (Test-Path -LiteralPath $RamMap -PathType Leaf)) { $RamMap = '' }

$allClients = 'osu-rs,lazer,stable'
$noStable = 'osu-rs,lazer'
# stable needs no change when it is run only where its layout already fits (the script never edits its cfg)
$stableExclusive = $StableLayout -in @('exclusive', 'unknown')
$stableBorderless = $StableLayout -in @('borderless', 'unknown')
$notes = @()
$ColdCmd = Join-Path $Out 'cold-cmd.cmd'

function New-Step($id, $label, $stableOk, $argList) {
    $clients = if ($stableOk) { $allClients } else { $noStable }
    [pscustomobject]@{ Id = $id; Label = $label; Clients = $clients; StableOk = $stableOk; Args = @($argList + @('--clients', $clients)); Note = $(if ($stableOk) { '' } else { 'stable skipped' }) }
}

$exclusive = New-Step 'exclusive-unlimited' 'exclusive' $stableExclusive @('--scenario', 'exclusive')
$borderless = New-Step 'borderless-unlimited' 'borderless' $stableBorderless @('--scenario', 'borderless')
$warm = New-Step 'launch-warm' 'launch warm' $stableBorderless @('--scenario', 'launch', '--start', 'warm')
$cold = $null
if ($RamMap) {
    $cold = New-Step 'launch-cold' 'launch cold' $stableBorderless @('--scenario', 'launch', '--start', 'cold', '--cold-cmd', $ColdCmd)
} else {
    $notes += 'cold launch not run: RAMMap64.exe was not found (pass -RamMap <path>; run RAMMap once by hand first to accept its licence)'
}
# the order that lets stable keep the layout it already has: its own layout's scenarios first
if ($StableLayout -eq 'borderless') { $steps = @($borderless, $warm, $cold, $exclusive) } else { $steps = @($exclusive, $borderless, $warm, $cold) }
$steps = @($steps | Where-Object { $_ })
foreach ($s in $steps) {
    if (-not $s.StableOk) { $notes += "stable skipped in $($s.Label): its layout is '$StableLayout' and this scenario needs another; the script never edits its cfg" }
}
$notes += 'vsync scenario not run (optional; stable needs its frame limiter set to vsync by hand)'
$notes = @($notes | Select-Object -Unique)
$assets = Join-Path $Out 'assets.json'

Write-Host "run-all: stable layout '$StableLayout'; results in $Out; $Rounds rounds per scenario"
foreach ($s in $steps) {
    Write-Host ("  scenario {0,-20} clients {1,-20} python tools\bench\run_bench.py {2} --rounds {3} --out {4}" -f $s.Label, $s.Clients, ($s.Args -join ' '), $Rounds, $Out)
}
Write-Host "  charts   python tools\readme\bench_chart.py $Out/bench-results.json --out $Out/svg"
foreach ($n in $notes) { Write-Host "  note: $n" }
if ($PlanOnly) { exit 0 }

# ---- 3. checks that must hold before three hours are spent
foreach ($need in @(@($PresentMon, 'PresentMon (.tools\presentmon\PresentMon.exe)'), @((Join-Path $Repo 'osu-rs.exe'), 'osu-rs.exe in the repo root (bash tools/install-local.sh)'),
        @($Lazer, 'portable lazer'), @($Stable, 'osu! stable'))) {
    if (-not (Test-Path -LiteralPath $need[0] -PathType Leaf)) { Stop-Run "missing: $($need[1]) at $($need[0])" }
}
$running = @(Get-Process -Name 'osu!', 'osu-rs', 'osu-app', 'osu-pure' -ErrorAction SilentlyContinue)
if ($running.Count -gt 0) {
    Stop-Run ('osu is running (' + (($running | ForEach-Object { "$($_.ProcessName) pid $($_.Id)" }) -join ', ') + '). Close it; this script ends only what it started.')
}

# ---- 4. remove the old background task and its folder (the earlier design), without following links
$task = Get-ScheduledTask -TaskName $OldTask -ErrorAction SilentlyContinue
if ($task) {
    Write-Host "run-all: removing the old scheduled task $OldTask"
    try { Stop-ScheduledTask -TaskName $OldTask -ErrorAction SilentlyContinue } catch { }
    Unregister-ScheduledTask -TaskName $OldTask -Confirm:$false
}
if (Test-Path -LiteralPath $OldHome) {
    Write-Host "run-all: removing the old folder $OldHome (links are removed as links, never followed)"
    try { Remove-NoFollow $OldHome } catch { Write-Host "run-all: could not remove $OldHome completely: $($_.Exception.Message). Remove it by hand; the benchmark does not use it." }
}

New-Item -ItemType Directory -Force -Path $Out | Out-Null
if ($RamMap) { Set-Content -LiteralPath $ColdCmd -Value ('"' + $RamMap + '" -Et') -Encoding ASCII }
$log = Join-Path $Out 'run-all.log'
$started = Get-Date
"run-all started $($started.ToString('s')); stable layout $StableLayout" | Add-Content -LiteralPath $log

# ---- 5. the scenarios, one after the other (each ends with its own exit code: 0 complete, 2 incomplete)
$ran = @()
$first = $true
foreach ($s in $steps) {
    $argv = @($Bench) + $s.Args + @('--rounds', "$Rounds", '--out', $Out)
    if ($first -and (Test-Path -LiteralPath $assets)) { $argv += @('--assets', $assets) }
    $first = $false
    Write-Host ("`n=== {0} ({1}) started {2} ===" -f $s.Label, $s.Clients, (Get-Date).ToString('HH:mm:ss'))
    $t0 = Get-Date
    $ErrorActionPreference = 'Continue'   # Windows PowerShell turns a native program's stderr lines into errors
    & python @argv 2>&1 | ForEach-Object { $line = "$_"; $line; Add-Content -LiteralPath $log -Value $line }
    $code = $LASTEXITCODE
    $ErrorActionPreference = 'Stop'
    $ran += [pscustomobject]@{ Id = $s.Id; Label = $s.Label; Code = $code; Minutes = [math]::Round(((Get-Date) - $t0).TotalMinutes, 1); Note = $s.Note }
}

# ---- 6. charts and the one-screen summary
$results = Join-Path $Out 'bench-results.json'
$chartText = 'charts not made (no results file)'
if (Test-Path -LiteralPath $results) {
    $cargs = @($Chart, $results, '--out', (Join-Path $Out 'svg'))
    if ($ran | Where-Object { $_.Id -eq 'exclusive-unlimited' }) { $cargs += @('--scenario', 'exclusive-unlimited') }
    $ErrorActionPreference = 'Continue'
    $chartOut = (& python @cargs 2>&1 | ForEach-Object { "$_" }) -join ' '
    $chartCode = $LASTEXITCODE
    $ErrorActionPreference = 'Stop'
    $chartText = if ($chartCode -eq 0) { "charts: $(Join-Path $Out 'svg')" } else { "charts FAILED (exit $chartCode): $chartOut" }
}
$doc = $null
if (Test-Path -LiteralPath $results) { $doc = Get-Content -LiteralPath $results -Raw | ConvertFrom-Json }
$lines = @()
$lines += "run-all finished $((Get-Date).ToString('s')) after $([math]::Round(((Get-Date) - $started).TotalMinutes)) min; results $results"
$bad = @()
foreach ($r in $ran) {
    $sc = if ($doc) { @($doc.scenarios | Where-Object { $_.id -eq $r.Id }) | Select-Object -First 1 } else { $null }
    $status = if ($r.Code -eq 0 -and $sc -and $sc.complete) { 'complete' } elseif ($r.Code -eq 2 -and $sc) { 'INCOMPLETE' } else { "FAILED (exit $($r.Code))" }
    $line = '{0,-22} {1,-18} {2,6} min' -f $r.Id, $status, $r.Minutes
    if ($r.Note) { $line += "  [$($r.Note)]" }
    $lines += $line
    if ($sc -and $sc.window_mode_notes) {
        foreach ($why in @($sc.window_mode_notes)) { $lines += '    - ' + ([string]$why).Substring(0, [math]::Min(150, ([string]$why).Length)) }
    }
    if ($status -ne 'complete') {
        $bad += $r.Id
        $reasons = if ($sc -and $sc.incomplete_reasons) { @($sc.incomplete_reasons) } else { @('see ' + $log) }
        foreach ($why in ($reasons | Select-Object -First 4)) { $lines += '    - ' + ([string]$why).Substring(0, [math]::Min(150, ([string]$why).Length)) }
    }
}
$lines += if ($bad.Count) { 'INCOMPLETE or failed: ' + ($bad -join ', ') } else { 'All scenarios complete.' }
foreach ($n in $notes) { $lines += "not run / skipped: $n" }
$lines += $chartText
$lines += "log: $log"
$lines | Add-Content -LiteralPath $log
$lines | Set-Content -LiteralPath (Join-Path $Out 'run-all-summary.txt')
Write-Host "`n================ SUMMARY ================"
$lines | ForEach-Object { Write-Host $_ }
if ($bad.Count) { exit 2 } else { exit 0 }
