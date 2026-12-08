# One-time setup, run once from an administrator terminal:
#   powershell -NoProfile -ExecutionPolicy Bypass -File tools\bench\elevated\setup.ps1
# Copies the benchmark scripts and PresentMon into C:\ProgramData\osu-rs-bench (only administrators can change them) and
# registers the scheduled task "osu-rs-bench": it runs runner.ps1 with highest privileges in your desktop session, only
# when started (no schedule). An agent queues a job in %PUBLIC%\osu-rs-bench\job.txt and starts it with
# `schtasks /run /tn osu-rs-bench`; no prompt. Re-run this setup after the benchmark scripts change.
# Remove everything: Unregister-ScheduledTask osu-rs-bench -Confirm:$false; Remove-Item -Recurse C:\ProgramData\osu-rs-bench
$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path (Join-Path $PSScriptRoot '..\..\..')).Path
$python = (Get-Command python -ErrorAction Stop).Source
$dest = 'C:\ProgramData\osu-rs-bench'
New-Item -ItemType Directory -Force (Join-Path $dest 'bench'), (Join-Path $dest 'presentmon') | Out-Null
Copy-Item (Join-Path $repo 'tools\bench\*.py') (Join-Path $dest 'bench') -Force
Copy-Item (Join-Path $PSScriptRoot 'runner.ps1'), (Join-Path $PSScriptRoot 'pm-probe.ps1') $dest -Force
Copy-Item (Join-Path $repo '.tools\presentmon\*') (Join-Path $dest 'presentmon') -Recurse -Force
@{ repo = $repo; python = $python } | ConvertTo-Json | Set-Content (Join-Path $dest 'config.json')
# only administrators and SYSTEM may write; everyone else reads and runs
icacls $dest /inheritance:r /grant:r 'Administrators:(OI)(CI)F' 'SYSTEM:(OI)(CI)F' 'Users:(OI)(CI)RX' | Out-Null
New-Item -ItemType Directory -Force (Join-Path $env:PUBLIC 'osu-rs-bench') | Out-Null
$action = New-ScheduledTaskAction -Execute 'powershell.exe' -Argument "-NoProfile -ExecutionPolicy Bypass -WindowStyle Minimized -File `"$dest\runner.ps1`""
$principal = New-ScheduledTaskPrincipal -UserId "$env:USERDOMAIN\$env:USERNAME" -LogonType Interactive -RunLevel Highest
$settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -ExecutionTimeLimit (New-TimeSpan -Hours 6) -MultipleInstances IgnoreNew
Register-ScheduledTask -TaskName 'osu-rs-bench' -Action $action -Principal $principal -Settings $settings -Force | Out-Null
"set up: task osu-rs-bench, scripts in $dest, repo $repo, python $python"
