# Regenerates files in reference/golden from lazer's own code. Run from anywhere.
#   -Stage base   (default) objects for six mod sets and autoplay for NM, per map. Judge files are never touched.
#   -Stage samples  hit-sound files (`samples`, no mods: sounds do not depend on mods) per map. Never touches another kind of file.
#   -Stage stars  `stars` (star rating and skill ratings for a fixed list of mod sets) per map. Never touches another kind of file.
#   -Stage classic  the Classic mod (CL) on dense maps: its own autoplay, frames and judge files, with each setting off in turn.
#                 Never touches a file of another mod set. Needs the base stage's NM autoplay files.
#   -Stage mods   the beatmap mods Mirror (MR), Random (RD) and Target Practice (TP): `objects` on ten maps, and autoplay, frames and judge files on three;
#                 `mod-probe.json` (System.Random streams, LengthFast).
#                 Never touches a file of another mod set. File names carry the mod settings: `RD_Seed=1234_AngleSharpness=5` stands for `RD:Seed=1234;AngleSharpness=5`.
#   -Stage assist  the input, assist and judging mods (RX, AP, SO, ST, AL, SG, AC): their own autoplay, frames and judge files. Never touches a file of
#                 another mod set. Needs the built tool and the base stage's maps.
#   -Stage judge  frames (perturb) and judge files: `auto` on all maps, the other profiles on five maps, mixed with HR and EZ.
#                 Needs the base stage's NM autoplay files. Never rewrites an objects or autoplay file.
# Needs the built tool: .tools\dotnet\dotnet.exe build -c Release -o bin  (in tools\lazer-oracle)
#   -Stage pp-mods  `pp-mods` (star rating and performance of every osu!standard mod, alone and combined) on ten maps, into golden\pp-mods.
#                 Never touches another kind of file.
#   -Stage string-compare  `string-compare` (the sign of `Comparer<string>.Default` for every pair of `golden\string-compare\strings.txt`: song select's group title
#                 tie-break) into golden\string-compare\string-compare.json. Runs with the system's globalization (ICU/NLS) on, which the tool's own
#                 runtimeconfig turns off (InvariantGlobalization, so culture compares would be ordinal). Never touches another kind of file.
#   -Stage breaks  `breaks` (Player.IsBreakTime: BreakTracker's periods, the gameplay start and probe times) per map that has a break line, into golden\<map>.breaks.json.
#                 Never touches another kind of file.
#   -Stage pp-replay  `pp-replay` (per-judgement live pp of a replay) into golden\.
#                 Never touches another kind of file.
param([ValidateSet('base', 'judge', 'classic', 'assist', 'samples', 'stars', 'mods', 'pp-mods', 'pp-replay', 'string-compare', 'breaks')][string]$Stage = 'base')
$ErrorActionPreference = 'Stop'
$root = Resolve-Path (Join-Path $PSScriptRoot '..\..')
$dotnet = Join-Path $root '.tools\dotnet\dotnet.exe'
$env:DOTNET_ROOT = Join-Path $root '.tools\dotnet'
$dll = Join-Path $PSScriptRoot 'bin\lazer-oracle.dll'
$golden = Join-Path $root 'reference\golden'
if (-not (Test-Path $dll)) { throw "Build the tool first: $dll is missing." }


# ---------------------------------------------------------------------------------------------------------------------
# judge stage
# ---------------------------------------------------------------------------------------------------------------------
$script:classicAutoDone = @()
function Invoke-JudgeStage {
    $seed = 1
    $parallel = 3         # judge runs at once; the PC is shared with other builds
    $retries = 5          # a run can stall while loading (seen once with three starting together): it errors out, we run it again
    $scratch = Join-Path ([IO.Path]::GetTempPath()) 'lazer-oracle-judge-stage'
    New-Item -ItemType Directory -Force $scratch | Out-Null
    $maps = Join-Path $root 'reference\maps'

    # (map, mods, profile): auto on every map; the other profiles on five maps with NM; mixed also with HR and EZ.
    $jobs = @()
    # (the snd_* maps were added for the samples stage and have no autoplay file, so no judge file)
    foreach ($m in Get-ChildItem $maps -Filter *.osu | Sort-Object Name) { if (Test-Path (Join-Path $golden "$($m.BaseName).NM.autoplay.json")) { $jobs += ,@($m.BaseName, 'NM', 'auto') } }
    foreach ($m in @('stacks', 'repeat_sliders', 'spinner_heavy', 'catmull', 'old_v5')) {
        foreach ($p in @('timing', 'aim', 'sliders', 'spinners', 'notelock', 'mixed')) { $jobs += ,@($m, 'NM', $p) }
    }
    $jobs += ,@('stacks', 'HR', 'mixed')
    $jobs += ,@('repeat_sliders', 'EZ', 'mixed')

    if ($Stage -eq 'mods') {
        $jobs = @()
        foreach ($m in @('stacks', 'repeat_sliders', 'spinner_heavy')) {
            foreach ($spec in (Get-ModsStageSpecs)) {
                foreach ($p in @('auto', 'mixed')) { $jobs += ,@($m, $spec, $p, (ConvertTo-ModsTag $spec)) }
            }
        }
    }
    if ($Stage -eq 'classic') {
        # (map, mods as the oracle takes them, profile, file tag). Tags: CL = defaults; each setting off in turn; all three rule settings
        # off; the two settings that change no rule off (the judge must not notice); Classic with Hard Rock.
        $jobs = @()
        $sets = @(
            @('CL', 'CL'),
            @('CL-sliders0', 'CL:NoSliderHeadAccuracy=false'),
            @('CL-lock0', 'CL:ClassicNoteLock=false'),
            @('CL-health0', 'CL:ClassicHealth=false'),
            @('CL-rules0', 'CL:NoSliderHeadAccuracy=false;ClassicNoteLock=false;ClassicHealth=false'),
            @('CL-extras0', 'CL:AlwaysPlayTailSample=false;FadeHitCircleEarly=false')
        )
        foreach ($m in @('stacks', 'repeat_sliders')) {
            foreach ($p in @('auto', 'timing', 'aim', 'sliders', 'notelock', 'mixed')) { $jobs += ,@($m, 'CL', $p, 'CL') }
            foreach ($set in $sets[1..5]) { foreach ($p in @('auto', 'sliders', 'notelock', 'mixed')) { $jobs += ,@($m, $set[1], $p, $set[0]) } }
        }
        foreach ($m in @('old_v5', 'catmull', 'spinner_heavy', 'linear', 'multi_bpm')) {
            foreach ($p in @('auto', 'notelock', 'mixed')) { $jobs += ,@($m, 'CL', $p, 'CL') }
        }
        $jobs += ,@('stacks', 'CL+HR', 'mixed', 'CL+HR')
    }

    if ($Stage -eq 'assist') {
        # The input, assist and judging mods: Relax (RX), Autopilot (AP), Spun Out (SO), Strict Tracking (ST), Alternate (AL), Single Tap (SG)
        # and Accuracy Challenge (AC) with its settings. (map, mods as the oracle takes them, profile, file tag). Each mod set has the autoplay
        # frames of its own (`<map>.<tag>.autoplay.json`, a golden) and perturbed frames; Relax's keys are dropped by the oracle (a legacy
        # replay carries none); Autopilot's cursor frames are the autoplay golden of the same tag.
        $jobs = @()
        $sets = @(
            @('RX', 'RX', @('stacks', 'repeat_sliders', 'spinner_heavy', 'catmull'), @('auto', 'aim', 'sliders', 'spinners', 'mixed')),
            @('AP', 'AP', @('stacks', 'repeat_sliders', 'spinner_heavy'), @('auto', 'timing', 'notelock', 'mixed')),
            @('SO', 'SO', @('spinner_heavy', 'stacks', 'catmull'), @('auto', 'spinners', 'mixed')),
            @('ST', 'ST', @('stacks', 'repeat_sliders', 'catmull', 'bezier_heavy'), @('auto', 'sliders', 'aim', 'mixed')),
            @('AL', 'AL', @('stacks', 'repeat_sliders', 'catmull'), @('auto', 'timing', 'notelock', 'mixed')),
            @('SG', 'SG', @('stacks', 'repeat_sliders', 'catmull'), @('auto', 'timing', 'notelock', 'mixed')),
            # Accuracy Challenge: the defaults (0.9, maximum achievable), a high minimum on the standard accuracy, and the highest minimum
            @('AC', 'AC', @('stacks', 'repeat_sliders'), @('auto', 'aim', 'mixed')),
            @('AC-std97', 'AC:MinimumAccuracy=0.97;AccuracyJudgeMode=Standard', @('stacks', 'repeat_sliders'), @('auto', 'aim', 'mixed')),
            @('AC-max999', 'AC:MinimumAccuracy=0.999;Restart=true', @('stacks', 'repeat_sliders'), @('auto', 'aim', 'mixed'))
        )
        foreach ($set in $sets) {
            foreach ($m in $set[2]) { foreach ($p in $set[3]) { $jobs += ,@($m, $set[1], $p, $set[0]) } }
        }
        $jobs += ,@('stacks', 'RX+HR', 'mixed', 'HR+RX')
        $jobs += ,@('stacks', 'ST+HD', 'mixed', 'HD+ST')
        $jobs += ,@('catmull', 'AP+HR', 'mixed', 'AP+HR')
    }

    # 1. inputs: autoplay frames (golden for NM, a scratch copy for other mods) and perturbed frames. Quick, run one by one.
    $ready = @()
    $skipped = @()
    $failedPerturb = @()
    foreach ($j in $jobs) {
        $name, $mods, $prof, $tagOverride = $j
        $mapFile = Join-Path $maps "$name.osu"
        $tag = if ($tagOverride) { $tagOverride } else { (($mods -split '\+') | Sort-Object) -join '+' }
        $judgeOut = Join-Path $golden "$name.$tag.$prof.judge.json"

        if ($mods -eq 'NM') { $auto = Join-Path $golden "$name.NM.autoplay.json" }
        elseif ($Stage -in 'classic', 'assist', 'mods') {
            # the Classic files are goldens of their own: an autoplay file per tag, written here
            $auto = Join-Path $golden "$name.$tag.autoplay.json"
            if (-not (Test-Path $auto) -or $script:classicAutoDone -notcontains $auto) {
                & $dotnet $dll autoplay $mapFile --mods $mods -o $auto | Out-Null
                if ($LASTEXITCODE -ne 0) { $failedPerturb += "$name.$tag autoplay"; continue }
                $script:classicAutoDone += $auto
            }
        }
        else {
            $auto = Join-Path $scratch "$name.$tag.autoplay.json"
            & $dotnet $dll autoplay $mapFile --mods $mods -o $auto | Out-Null
            if ($LASTEXITCODE -ne 0) { $failedPerturb += "$name.$tag autoplay"; continue }
        }
        if (-not (Test-Path $auto)) { throw "missing $auto (run the base stage first)" }

        if ($prof -eq 'auto') { $frames = $auto }
        else {
            $frames = Join-Path $golden "$name.$tag.$prof.frames.json"
            & $dotnet $dll perturb $auto --profile $prof --seed $seed --map $mapFile --mods $mods -o $frames
            if ($LASTEXITCODE -eq 3) { $skipped += "$name.$tag.$prof"; if (Test-Path $judgeOut) { Remove-Item $judgeOut }; continue }
            if ($LASTEXITCODE -ne 0) { $failedPerturb += "$name.$tag.$prof perturb"; continue }
        }
        $ready += ,@($mapFile, $frames, $mods, $judgeOut)
    }

    # 2. judge runs, `$parallel` at a time, started a few seconds apart.
    $failed = @() + $failedPerturb
    $judged = 0
    $queue = New-Object System.Collections.Queue
    foreach ($r in $ready) { $queue.Enqueue(@{ Job = $r; Try = 1 }) }
    $running = @()

    while ($queue.Count -gt 0 -or $running.Count -gt 0) {
        while ($queue.Count -gt 0 -and $running.Count -lt $parallel) {
            $item = $queue.Dequeue()
            $mapFile, $frames, $mods, $judgeOut = $item.Job
            $log = "$judgeOut.log"
            $argList = @('"' + $dll + '"', 'judge', '"' + $mapFile + '"', '"' + $frames + '"', '--mods', $mods, '-o', '"' + $judgeOut + '"')
            $proc = Start-Process -FilePath $dotnet -ArgumentList $argList -NoNewWindow -PassThru -RedirectStandardOutput $log -RedirectStandardError "$log.err"
            $null = $proc.Handle
            $running += ,@{ Proc = $proc; Item = $item; Log = $log }
            Start-Sleep -Seconds 6
        }
        Start-Sleep -Milliseconds 500
        $still = @()
        foreach ($r in $running) {
            if (-not $r.Proc.HasExited) { $still += ,$r; continue }
            $out = [IO.Path]::GetFileName($r.Item.Job[3])
            if ($r.Proc.ExitCode -eq 0) { $judged++; Write-Host ("judged  " + $out + "  " + ((Get-Content $r.Log | ForEach-Object { $_ -replace ' -> .*$', '' }) -join ' | ')) }
            elseif ($r.Item.Try -lt $retries) {
                Write-Host "retry   $out (try $($r.Item.Try) failed: $((Get-Content "$($r.Log).err" -TotalCount 1)))"
                $r.Item.Try++
                $queue.Enqueue($r.Item)
            }
            else { $failed += $out }
            if ($r.Proc.ExitCode -eq 0 -or $r.Item.Try -ge $retries) { Remove-Item $r.Log, "$($r.Log).err" -ErrorAction SilentlyContinue }
        }
        $running = $still
    }

    Write-Host "make-golden judge: $judged judge files written, $($skipped.Count) skipped (profile has nothing to do), $($failed.Count) failed"
    $skipped | ForEach-Object { Write-Host "SKIPPED: $_" }
    $failed | ForEach-Object { Write-Host "FAILED: $_" }
    if ($failed.Count) { exit 1 }
}

# `RD:Seed=1;AngleSharpness=5+EZ` -> the tag in file names: codes alphabetical, ':' and ';' become '_'
function ConvertTo-ModsTag([string]$spec) { return (($spec -split '\+' | Sort-Object { ($_ -split ':')[0] }) -join '+') -replace '[:;]', '_' }

# the mod sets of the mods stage: settings in the form the oracle takes them
function Get-ModsStageSpecs { return @('MR:Reflection=Horizontal', 'MR:Reflection=Vertical', 'MR:Reflection=Both', 'RD:Seed=1234', 'RD:Seed=42;AngleSharpness=3', 'RD:Seed=7;AngleSharpness=10', 'TP:Seed=1234', 'TP:Seed=99;Metronome=false', 'HR+TP:Seed=5', 'EZ+RD:Seed=5', 'HD+MR:Reflection=Both', 'DA:ExtendedLimits=true;ApproachRate=11;CircleSize=11', 'DA:ExtendedLimits=true;ApproachRate=-5;OverallDifficulty=11;DrainRate=11') }

if ($Stage -in 'judge', 'classic', 'assist', 'mods') {
    if ($Stage -eq 'mods') {
        $written = 0
        $failed = @()
        $maps = Join-Path $root 'reference\maps'
        foreach ($name in @('stacks', 'repeat_sliders', 'catmull', 'bezier_heavy', 'linear', 'long_hard', 'multi_bpm', 'old_v5', 'perfect_curve', 'spinner_heavy')) {
            foreach ($spec in (Get-ModsStageSpecs)) {
                $out = Join-Path $golden "$name.$(ConvertTo-ModsTag $spec).objects.json"
                & $dotnet $dll objects (Join-Path $maps "$name.osu") --mods $spec -o $out | Out-Null
                if ($LASTEXITCODE -ne 0) { $failed += $out } else { $written++ }
            }
            # objects only (no judge files): Random after a vertical flip (HR, Mirror), where lazer's PathControlPoint keeps a zero's sign; Hidden with Target Practice (lazer's mod order: the oracle sorts by acronym like BeatmapDifficultyCache, the mod screen by type, both put Hidden first)
            foreach ($spec in @('HR+RD:Seed=5;AngleSharpness=9', 'MR:Reflection=Vertical+RD:Seed=5;AngleSharpness=9', 'HD+TP:Seed=22')) {
                $out = Join-Path $golden "$name.$(ConvertTo-ModsTag $spec).objects.json"
                & $dotnet $dll objects (Join-Path $maps "$name.osu") --mods $spec -o $out | Out-Null
                if ($LASTEXITCODE -ne 0) { $failed += $out } else { $written++ }
            }
                }
        & $dotnet $dll mod-probe -o (Join-Path $golden 'mod-probe.json') | Out-Null
        if ($LASTEXITCODE -ne 0) { $failed += 'mod-probe.json' } else { $written++ }
        Write-Host "make-golden mods: $written files written, $($failed.Count) failed"
        $failed | ForEach-Object { Write-Host "FAILED: $_" }
        if ($failed.Count) { exit 1 }
    }
    Invoke-JudgeStage; exit 0
}

# ---------------------------------------------------------------------------------------------------------------------
# samples stage: which hit sounds lazer plays, per map (NM only; the sounds do not depend on mods)
# ---------------------------------------------------------------------------------------------------------------------
if ($Stage -eq 'samples') {
    $written = 0
    $failed = @()
    foreach ($map in Get-ChildItem (Join-Path $root 'reference\maps') -Filter *.osu | Sort-Object Name) {
        $out = Join-Path $golden "$($map.BaseName).NM.samples.json"
        & $dotnet $dll samples $map.FullName --mods NM -o $out | Out-Null
        if ($LASTEXITCODE -ne 0) { $failed += $out } else { $written++ }
    }
    Write-Host "make-golden samples: $written files written, $($failed.Count) failed"
    $failed | ForEach-Object { Write-Host "FAILED: $_" }
    if ($failed.Count) { exit 1 }
    exit 0
}

# ---------------------------------------------------------------------------------------------------------------------
# stars stage: lazer's OsuDifficultyCalculator for a fixed list of mod sets, per map (<map>.stars.json)
# ---------------------------------------------------------------------------------------------------------------------
if ($Stage -eq 'stars') {
    $written = 0
    $failed = @()
    foreach ($map in Get-ChildItem (Join-Path $root 'reference\maps') -Filter *.osu | Sort-Object Name) {
        $out = Join-Path $golden "$($map.BaseName).stars.json"
        & $dotnet $dll stars $map.FullName -o $out | Out-Null
        if ($LASTEXITCODE -ne 0) { $failed += $out } else { $written++ }
    }
    Write-Host "make-golden stars: $written files written, $($failed.Count) failed"
    $failed | ForEach-Object { Write-Host "FAILED: $_" }
    if ($failed.Count) { exit 1 }
    exit 0
}

if ($Stage -eq 'breaks') {
    $written = 0
    $failed = @()
    foreach ($map in Get-ChildItem (Join-Path $root 'reference\maps') -Filter *.osu | Sort-Object Name) {
        if (-not (Select-String -Path $map.FullName -Pattern '^2,-?\d+,-?\d+' -Quiet)) { continue }
        $out = Join-Path $golden "$($map.BaseName).breaks.json"
        & $dotnet $dll breaks $map.FullName -o $out | Out-Null
        if ($LASTEXITCODE -ne 0) { $failed += $out } else { $written++ }
    }
    Write-Host "make-golden breaks: $written files written, $($failed.Count) failed"
    $failed | ForEach-Object { Write-Host "FAILED: $_" }
    if ($failed.Count) { exit 1 }
    exit 0
}

# ---------------------------------------------------------------------------------------------------------------------
# string-compare stage: lazer's group title tie-break (`Comparer<string>.Default` on the system culture) for every pair of a list of strings
# ---------------------------------------------------------------------------------------------------------------------
if ($Stage -eq 'string-compare') {
    $config = Get-Content (Join-Path $PSScriptRoot 'bin\lazer-oracle.runtimeconfig.json') -Raw | ConvertFrom-Json
    $config.runtimeOptions.configProperties.'System.Globalization.Invariant' = $false
    $temp = Join-Path ([IO.Path]::GetTempPath()) "lazer-oracle-string-compare-$PID.runtimeconfig.json"
    $config | ConvertTo-Json -Depth 8 | Set-Content $temp -Encoding utf8
    try {
        $dir = Join-Path $golden 'string-compare'
        & $dotnet exec --runtimeconfig $temp --depsfile (Join-Path $PSScriptRoot 'bin\lazer-oracle.deps.json') $dll string-compare (Join-Path $dir 'strings.txt') -o (Join-Path $dir 'string-compare.json')
        if ($LASTEXITCODE -ne 0) { Write-Host 'FAILED: string-compare.json'; exit 1 }
    } finally { Remove-Item $temp -ErrorAction SilentlyContinue }
    exit 0
}

# ---------------------------------------------------------------------------------------------------------------------
# pp-mods stage: lazer's difficulty and performance calculators for every mod, alone and combined (golden\pp-mods\<map>.pp-mods.json)
# ---------------------------------------------------------------------------------------------------------------------
if ($Stage -eq 'pp-mods') {
    $written = 0
    $failed = @()
    foreach ($name in @('bezier_heavy', 'catmull', 'linear', 'long_hard', 'multi_bpm', 'old_v5', 'perfect_curve', 'repeat_sliders', 'spinner_heavy', 'stacks')) {
        $out = Join-Path $golden "pp-mods\$name.pp-mods.json"
        & $dotnet $dll pp-mods (Join-Path $root "reference\maps\$name.osu") -o $out | Out-Null
        if ($LASTEXITCODE -ne 0) { $failed += $out } else { $written++ }
    }
    Write-Host "make-golden pp-mods: $written files written, $($failed.Count) failed"
    $failed | ForEach-Object { Write-Host "FAILED: $_" }
    if ($failed.Count) { exit 1 }
    exit 0
}

# ---------------------------------------------------------------------------------------------------------------------
# pp-replay stage: lazer's PerformancePointsCounter values on a replay
# ---------------------------------------------------------------------------------------------------------------------
if ($Stage -eq 'pp-replay') {
    $written = 0
    $failed = @()
    $mapFile = Join-Path $root 'reference\maps\repeat_sliders.osu'
    $framesFile = Join-Path $golden 'repeat_sliders.NM.mixed.frames.json'
    # the leading comma keeps a one-row list a list of rows (PowerShell flattens @(@(...)))
    $runs = @(
        ,@((Join-Path $golden 'repeat_sliders.NM.mixed.pp-replay.json'), @('pp-replay', $mapFile, $framesFile, '--mods', 'NM'))
    )
    foreach ($r in $runs) {
        $out, $oracleArgs = $r
        $ok = $false
        for ($try = 1; $try -le 3; $try++) {
            & $dotnet $dll @oracleArgs -o $out | Out-Null
            if ($LASTEXITCODE -eq 0) { $ok = $true; break }
        }
        if ($ok) { $written++ } else { $failed += $out }
    }
    Write-Host "make-golden pp-replay: $written files written, $($failed.Count) failed"
    $failed | ForEach-Object { Write-Host "FAILED: $_" }
    if ($failed.Count) { exit 1 }
    exit 0
}

# Mod sets as the user types them; file names use the codes in alphabetical order (SCHEMA.md).
$modSets = @('NM', 'HR', 'EZ', 'DT', 'HR+DT', 'EZ+HT')
$written = 0
$failed = @()

function Invoke-Oracle([string[]]$oracleArgs, [string]$out) {
    & $dotnet $dll @oracleArgs -o $out | Out-Null
    if ($LASTEXITCODE -ne 0) { $script:failed += $out } else { $script:written++ }
}

foreach ($map in Get-ChildItem (Join-Path $root 'reference\maps') -Filter *.osu | Sort-Object Name) {
    $name = $map.BaseName
    foreach ($mods in $modSets) {
        $tag = (($mods -split '\+') | Sort-Object) -join '+'
        Invoke-Oracle @('objects', $map.FullName, '--mods', $mods) (Join-Path $golden "$name.$tag.objects.json")
    }
    Invoke-Oracle @('autoplay', $map.FullName, '--mods', 'NM') (Join-Path $golden "$name.NM.autoplay.json")
}

Write-Host "make-golden: $written files written, $($failed.Count) failed"
$failed | ForEach-Object { Write-Host "FAILED: $_" }
if ($failed.Count) { exit 1 }
