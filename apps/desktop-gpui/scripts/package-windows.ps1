# Build a portable Windows x64 zip containing Omdb.exe and its notices.
# Run natively on Windows: pwsh -File apps/desktop-gpui/scripts/package-windows.ps1
$ErrorActionPreference = 'Stop'

$Root = (Resolve-Path (Join-Path $PSScriptRoot '..\..\..')).Path
$Manifest = Join-Path $Root 'apps\desktop-gpui\Cargo.toml'
$Version = (Select-String -Path $Manifest -Pattern '^version = "(.+)"' |
    Select-Object -First 1).Matches[0].Groups[1].Value

if ($env:SKIP_BUILD -ne '1') {
    cargo build --release --manifest-path (Join-Path $Root 'apps\desktop-gpui\Cargo.toml')
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}

$Binary = Join-Path $Root 'apps\desktop-gpui\target\release\omdb.exe'
if (-not (Test-Path $Binary)) {
    throw "missing build output: $Binary"
}

$OutDir = Join-Path $Root 'dist\desktop-gpui'
$Stage = Join-Path $OutDir "Omdb-$Version-windows-x64"
$Zip = Join-Path $OutDir "Omdb-$Version-windows-x64.zip"

if (Test-Path $Stage) { Remove-Item -Recurse -Force $Stage }
New-Item -ItemType Directory -Force -Path $Stage | Out-Null

Copy-Item $Binary (Join-Path $Stage 'Omdb.exe')
Copy-Item (Join-Path $Root 'LICENSE') $Stage
Copy-Item (Join-Path $Root 'NOTICE') $Stage
Copy-Item (Join-Path $Root 'README.md') $Stage

if (Test-Path $Zip) { Remove-Item -Force $Zip }
Compress-Archive -Path (Join-Path $Stage '*') -DestinationPath $Zip

Write-Output "packaged Omdb $Version for windows-x64"
Write-Output "  $Stage"
Write-Output "  $Zip"