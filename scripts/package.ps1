# Build Iris Desktop + Iris Bridge and package them as a per-user MSI,
# a portable ZIP, and a SHA256SUMS.txt manifest.
# Optional Authenticode signing uses a certificate already in the user's
# certificate store (thumbprint from -CertificateThumbprint or
# IRIS_SIGN_CERT_THUMBPRINT). No certificate/private key is stored by this repo.
param(
    [switch]$SkipBuild,
    [switch]$Sign,
    [string]$CertificateThumbprint = $env:IRIS_SIGN_CERT_THUMBPRINT,
    [string]$TimestampUrl = "http://timestamp.digicert.com"
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

function Find-SignTool {
    $cmd = Get-Command signtool.exe -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }
    $kits = Join-Path ${env:ProgramFiles(x86)} "Windows Kits\10\bin"
    if (Test-Path $kits) {
        $found = Get-ChildItem $kits -Recurse -Filter signtool.exe -ErrorAction SilentlyContinue |
            Where-Object { $_.FullName -match "\\x64\\signtool\.exe$" } |
            Sort-Object FullName -Descending |
            Select-Object -First 1
        if ($found) { return $found.FullName }
    }
    return $null
}

function Invoke-Sign {
    param([string]$Path)
    if (-not $Sign) { return }
    if ([string]::IsNullOrWhiteSpace($CertificateThumbprint)) {
        throw "-Sign memerlukan -CertificateThumbprint atau environment IRIS_SIGN_CERT_THUMBPRINT."
    }
    $signtool = Find-SignTool
    if (-not $signtool) {
        throw "signtool.exe tidak ditemukan (install Windows SDK Signing Tools)."
    }
    & $signtool sign /sha1 $CertificateThumbprint /fd SHA256 /tr $TimestampUrl /td SHA256 $Path
    if ($LASTEXITCODE -ne 0) { throw "signtool gagal untuk $Path" }
}

if (-not $SkipBuild) {
    cargo build --release -p iris-desktop -p iris-bridge
    if ($LASTEXITCODE -ne 0) { throw "cargo build release gagal" }
}

$releaseDir = (Resolve-Path (Join-Path $root "target\release")).Path
$desktop = Join-Path $releaseDir "Iris.exe"
$bridge = Join-Path $releaseDir "iris-bridge.exe"
$icon = (Resolve-Path (Join-Path $root "resources\icons\iris.ico")).Path
foreach ($bin in @($desktop, $bridge)) {
    if (-not (Test-Path $bin)) { throw "Binary belum ada: $bin (jalankan tanpa -SkipBuild)" }
}

$cargoToml = Get-Content (Join-Path $root "Cargo.toml") -Raw
$match = [regex]::Match($cargoToml, '(?ms)\[workspace\.package\].*?^\s*version\s*=\s*"([^"]+)"')
if (-not $match.Success) { throw "Versi workspace tidak ditemukan di Cargo.toml" }
$version = $match.Groups[1].Value

$dist = Join-Path $root "dist"
New-Item -ItemType Directory -Force -Path $dist | Out-Null
$msi = Join-Path $dist "Iris-$version-x64.msi"

Invoke-Sign $desktop
Invoke-Sign $bridge

$wixCmd = Get-Command wix.exe -ErrorAction SilentlyContinue
if (-not $wixCmd) {
    $wixCmd = Get-Command wix -ErrorAction SilentlyContinue
}
if ($wixCmd) {
    $wixExe = $wixCmd.Source
} else {
    $dotnetTool = Join-Path $env:USERPROFILE ".dotnet\tools\wix.exe"
    if (Test-Path $dotnetTool) {
        $wixExe = $dotnetTool
    } else {
        throw "WiX Toolset tidak ditemukan. Jalankan: dotnet tool install --global wix"
    }
}
if ($msi -and (Test-Path $msi)) { Remove-Item $msi -Force }

$wxs = Join-Path $root "installer\Iris.wxs"
& $wixExe build $wxs -arch x64 -d "Version=$version" -d "ReleaseDir=$releaseDir" -d "IconPath=$icon" -o $msi
if ($LASTEXITCODE -ne 0) { throw "wix build gagal" }

Invoke-Sign $msi
Write-Host "MSI dibuat: $msi"

$portableZip = Join-Path $dist "Iris-$version-windows-x64-portable.zip"
if (Test-Path $portableZip) { Remove-Item $portableZip -Force }

$staging = Join-Path ([System.IO.Path]::GetTempPath()) ("iris-portable-" + [Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path $staging | Out-Null
try {
    Copy-Item $desktop (Join-Path $staging "Iris.exe")
    Copy-Item $bridge (Join-Path $staging "iris-bridge.exe")
    $portableReadme = Join-Path $root "installer\PORTABLE_README.txt"
    if (Test-Path $portableReadme) {
        Copy-Item $portableReadme (Join-Path $staging "README.txt")
    }
    Compress-Archive -Path (Join-Path $staging "*") -DestinationPath $portableZip -Force
} finally {
    Remove-Item $staging -Recurse -Force -ErrorAction SilentlyContinue
}
Write-Host "Portable ZIP dibuat: $portableZip"

$checksumFile = Join-Path $dist "SHA256SUMS.txt"
$lines = foreach ($asset in @($msi, $portableZip)) {
    $hash = (Get-FileHash -Algorithm SHA256 -Path $asset).Hash.ToLowerInvariant()
    "$hash  $(Split-Path -Leaf $asset)"
}
Set-Content -Path $checksumFile -Value $lines -Encoding ascii
Write-Host "Checksum SHA-256 ditulis: $checksumFile"
