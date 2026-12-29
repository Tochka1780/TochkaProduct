$ErrorActionPreference = 'Stop'

$installerDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$rootDir = Split-Path -Parent $installerDir
$outExe = Join-Path $installerDir 'TochkaProduct-Setup.exe'

Push-Location $rootDir
try {
    cargo build --release
    if ($LASTEXITCODE -ne 0) { throw "Main app release build failed" }

    cargo build --release --manifest-path (Join-Path $installerDir 'Cargo.toml')
    if ($LASTEXITCODE -ne 0) { throw "Installer release build failed" }

    $builtSetup = Join-Path $installerDir 'target\release\TochkaProduct-Setup.exe'
    Copy-Item -Path $builtSetup -Destination $outExe -Force
    Write-Output "Installer built: $outExe ($((Get-Item $outExe).Length) bytes)"
}
finally {
    Pop-Location
}
