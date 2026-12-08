# PresentMon check (run by runner.ps1 as administrator): starts osu-rs muted on autoplay, records 3 s three ways
# (by process id, every process, by process id without display/input/GPU tracking) and writes what each produced.
$cfg = Get-Content 'C:\ProgramData\osu-rs-bench\config.json' -Raw | ConvertFrom-Json
$dir = Join-Path $env:PUBLIC 'osu-rs-bench'
$out = Join-Path $dir 'pm-probe.txt'
"admin: $(([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator))" | Out-File $out -Encoding utf8
$t = Join-Path $env:TEMP 'bench-probe-settings.json'
'{"schema":2,"display_mode":"borderless","frame_limit":"unlimited"}' | Set-Content $t
$env:OSU_RS_SETTINGS = $t
$pm = 'C:\ProgramData\osu-rs-bench\presentmon\PresentMon.exe'
$p = Start-Process -FilePath (Join-Path $cfg.repo 'osu-rs.exe') -ArgumentList 'gaster', 'blaster', '--pick', '1', '--auto', '--skin', 'argon', '--mute' -WorkingDirectory $cfg.repo -PassThru
Start-Sleep 6
$cases = @(
    @{ n = 'by-pid'; a = @('--process_id', "$($p.Id)") },
    @{ n = 'all'; a = @() },
    @{ n = 'by-pid-notrack'; a = @('--process_id', "$($p.Id)", '--no_track_display', '--no_track_input', '--no_track_gpu') }
)
foreach ($case in $cases) {
    $csv = Join-Path $dir "pm-probe-$($case.n).csv"
    Remove-Item $csv -ErrorAction SilentlyContinue
    $o = & $pm @($case.a) --output_file $csv --no_console_stats --session_name "osu_rs_probe_$($case.n)" --stop_existing_session --timed 3 --terminate_after_timed 2>&1
    "== $($case.n): exit $LASTEXITCODE" | Out-File $out -Append -Encoding utf8
    $o | Out-File $out -Append -Encoding utf8
    if (Test-Path $csv) {
        $r = Import-Csv $csv
        "rows $($r.Count)" | Out-File $out -Append -Encoding utf8
        $r | Group-Object Application, ProcessID | Sort-Object Count -Descending | Select-Object -First 5 Count, Name | Format-Table | Out-String | Out-File $out -Append -Encoding utf8
    } else { 'no csv' | Out-File $out -Append -Encoding utf8 }
}
if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force }
'done' | Out-File $out -Append -Encoding utf8
