# Runs one queued benchmark job with administrator rights (PresentMon's ETW tracing needs them).
# Started by the scheduled task "osu-rs-bench" (see setup.ps1), never by hand. It runs only the copies in
# C:\ProgramData\osu-rs-bench (writable by administrators only), and only run_bench.py with arguments that pass the
# check below, or the fixed PresentMon probe. The job is the first line of %PUBLIC%\osu-rs-bench\job.txt.
$ErrorActionPreference = 'Stop'
$home_dir = 'C:\ProgramData\osu-rs-bench'
$queue = Join-Path $env:PUBLIC 'osu-rs-bench'
$job_file = Join-Path $queue 'job.txt'
$log = Join-Path $queue 'runner.log'
function Write-Log($m) { "$(Get-Date -Format s) $m" | Out-File $log -Append -Encoding utf8 }
if (-not (Test-Path $job_file)) { Write-Log 'no job'; exit 1 }
$job = (Get-Content $job_file -TotalCount 1).Trim()
Remove-Item $job_file
Write-Log "job: $job"
$cfg = Get-Content (Join-Path $home_dir 'config.json') -Raw | ConvertFrom-Json
if ($job -eq 'pm-probe') {
    & powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $home_dir 'pm-probe.ps1') *>> $log
    Write-Log "pm-probe exit $LASTEXITCODE"
    exit 0
}
# run_bench arguments only: flags and plain values (letters, digits, - _ . , : / \ =), no quotes, no shell characters
$tokens = $job -split '\s+'
foreach ($t in $tokens) {
    if ($t -notmatch '^[A-Za-z0-9_\-.,:/\\=]+$') { Write-Log "refused token: $t"; exit 2 }
}
if ($tokens -contains '--presentmon' -or $tokens -contains '--cold-cmd') { Write-Log 'refused: --presentmon and --cold-cmd are fixed'; exit 2 }
$pm = Join-Path $home_dir 'presentmon\PresentMon.exe'
Set-Location $cfg.repo
& $cfg.python -I (Join-Path $home_dir 'bench\run_bench.py') @tokens --presentmon $pm --osu-rs (Join-Path $cfg.repo 'osu-rs.exe') *>> $log
Write-Log "run_bench exit $LASTEXITCODE"
