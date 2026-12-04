# Regenerates every file in reference/golden from lazer's own code. Run from anywhere.
# Needs the built tool: .tools\dotnet\dotnet.exe build -c Release -o bin  (in tools\lazer-oracle)
$ErrorActionPreference = 'Stop'
$root = Resolve-Path (Join-Path $PSScriptRoot '..\..')
$dotnet = Join-Path $root '.tools\dotnet\dotnet.exe'
$env:DOTNET_ROOT = Join-Path $root '.tools\dotnet'
$dll = Join-Path $PSScriptRoot 'bin\lazer-oracle.dll'
$golden = Join-Path $root 'reference\golden'
if (-not (Test-Path $dll)) { throw "Build the tool first: $dll is missing." }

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
