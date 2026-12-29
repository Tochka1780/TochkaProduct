$ErrorActionPreference = 'Stop'

$installerDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$rootDir = Split-Path -Parent $installerDir
$skiaManifest = Join-Path $rootDir 'skia_ui\Cargo.toml'
$installerManifest = Join-Path $installerDir 'Cargo.toml'
$outExe = Join-Path $installerDir 'TochkaProduct-Skia-Setup.exe'
$siteDir = Join-Path $rootDir 'site'
$siteDownloads = Join-Path $siteDir 'downloads'
$siteExe = Join-Path $siteDownloads 'TochkaProduct-Skia-Setup.exe'
$versionJson = Join-Path $siteDir 'version.json'

$buildId = (Get-Date).ToUniversalTime().ToString('yyyyMMdd-HHmmss')
$env:TOCHKA_BUILD_ID = $buildId

# Read package version from skia_ui/Cargo.toml
$cargoText = Get-Content $skiaManifest -Raw
$version = '0.1.0'
if ($cargoText -match 'version\s*=\s*"([^"]+)"') {
    $version = $Matches[1]
}

Push-Location $rootDir
try {
    cargo build --release --manifest-path $skiaManifest
    if ($LASTEXITCODE -ne 0) { throw "Skia app release build failed" }

    cargo build --release --manifest-path $installerManifest --bin TochkaProduct-Skia-Setup
    if ($LASTEXITCODE -ne 0) { throw "Skia installer release build failed" }

    $builtSetup = Join-Path $installerDir 'target\release\TochkaProduct-Skia-Setup.exe'
    Copy-Item -Path $builtSetup -Destination $outExe -Force

    New-Item -ItemType Directory -Path $siteDownloads -Force | Out-Null
    Copy-Item -Path $outExe -Destination $siteExe -Force

    $size = (Get-Item $outExe).Length
    $meta = [ordered]@{
        version = $version
        build_id = $buildId
        size = $size
        download_url = '/downloads/TochkaProduct-Skia-Setup.exe'
        notes = "Обновление TochkaProduct (Skia) v$version"
    }
    $jsonText = $meta | ConvertTo-Json
    [System.IO.File]::WriteAllText($versionJson, $jsonText, (New-Object System.Text.UTF8Encoding($false)))

    Write-Output "Skia installer built: $outExe ($size bytes)"
    Write-Output "Update metadata written: $versionJson (version=$version build_id=$buildId)"
}
finally {
    Pop-Location
}
