<#
.SYNOPSIS
    Build & package Zalo Lite (Rust Edition) for Windows x64.
.DESCRIPTION
    Compiles the release binary with Cargo and packages a portable ZIP + SHA256SUMS.txt into dist/.
#>
param(
    [string]$Target = "",
    [switch]$SkipBuild
)

$ErrorActionPreference = "Stop"
$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
Set-Location $RepoRoot

# Ensure cargo is in PATH if installed in default location
$CargoBin = Join-Path $env:USERPROFILE ".cargo\bin"
if (Test-Path $CargoBin) {
    $env:PATH = "$CargoBin;$env:PATH"
}

if (-not $SkipBuild) {
    Write-Host "[1/3] Building Zalo Lite (release)..." -ForegroundColor Cyan
    if ($Target) {
        cargo build --release --target $Target
    } else {
        cargo build --release
    }
    if ($LASTEXITCODE -ne 0) {
        throw "Cargo build failed with exit code $LASTEXITCODE"
    }
}

$ReleaseDir = if ($Target) {
    Join-Path $RepoRoot "target\$Target\release"
} else {
    Join-Path $RepoRoot "target\release"
}

$ExePath = Join-Path $ReleaseDir "zalo-lite.exe"
if (-not (Test-Path $ExePath)) {
    throw "Built binary not found at: $ExePath"
}

$DistRoot = Join-Path $RepoRoot "dist"
$StageDir = Join-Path $DistRoot "ZaloLite-Windows-x64"
$ZipPath  = Join-Path $DistRoot "ZaloLite-Windows-x64-Portable.zip"

Write-Host "[2/3] Staging portable package..." -ForegroundColor Cyan
if (Test-Path $StageDir) { Remove-Item -Recurse -Force $StageDir }
if (Test-Path $ZipPath)  { Remove-Item -Force $ZipPath }
New-Item -ItemType Directory -Force -Path $StageDir | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $StageDir "scripts") | Out-Null

Copy-Item $ExePath (Join-Path $StageDir "zalo-lite.exe") -Force
Copy-Item $ExePath (Join-Path $DistRoot "zalo-lite.exe") -Force

# Copy WebView2Loader.dll only for GNU toolchain builds (MSVC links WebView2LoaderStatic.lib statically)
$IsMsvc = $Target -match "msvc"
if (-not $IsMsvc) {
    $LoaderDll = Join-Path $ReleaseDir "WebView2Loader.dll"
    if (-not (Test-Path $LoaderDll)) {
        $FoundDll = Get-ChildItem -Path (Join-Path $ReleaseDir "build") -Filter "WebView2Loader.dll" -Recurse -ErrorAction SilentlyContinue |
            Where-Object { $_.FullName -match "x64" } | Select-Object -First 1
        if ($FoundDll) { $LoaderDll = $FoundDll.FullName }
    }
    if ($LoaderDll -and (Test-Path $LoaderDll)) {
        $ExeBytes = [System.IO.File]::ReadAllBytes($ExePath)
        $ExeAscii = [System.Text.Encoding]::ASCII.GetString($ExeBytes)
        if ($ExeAscii -match "WebView2Loader\.dll") {
            Copy-Item $LoaderDll (Join-Path $StageDir "WebView2Loader.dll") -Force
            Write-Host "  Included WebView2Loader.dll (dynamic link detected)" -ForegroundColor Yellow
        }
    }
}

foreach ($File in @("zalolite.ico", "install.bat", "update.bat", "uninstall.bat", "LICENSE", "README.md")) {
    $Src = Join-Path $RepoRoot $File
    if (Test-Path $Src) {
        Copy-Item $Src (Join-Path $StageDir $File) -Force
    }
}
foreach ($Script in @("install.ps1", "uninstall.ps1")) {
    $Src = Join-Path $RepoRoot "scripts\$Script"
    if (Test-Path $Src) {
        Copy-Item $Src (Join-Path $StageDir "scripts\$Script") -Force
    }
}

Write-Host "[3/3] Creating ZIP archive & checksums..." -ForegroundColor Cyan
# Normalize timestamps so Compress-Archive never fails on pre-1980 file dates (e.g. NuGet DLLs)
$Now = Get-Date
Get-ChildItem -Path $StageDir -Recurse -File | ForEach-Object {
    if ($_.LastWriteTime.Year -lt 1980 -or $_.LastWriteTime.Year -gt 2099) {
        $_.LastWriteTime = $Now
    }
}
Compress-Archive -Path (Join-Path $StageDir "*") -DestinationPath $ZipPath -CompressionLevel Optimal -Force

$ChecksumLines = @()
foreach ($Artifact in @("zalo-lite.exe", "ZaloLite-Windows-x64-Portable.zip")) {
    $Path = Join-Path $DistRoot $Artifact
    $Hash = (Get-FileHash -Path $Path -Algorithm SHA256).Hash.ToLowerInvariant()
    $ChecksumLines += "$Hash  $Artifact"
}
$ChecksumPath = Join-Path $DistRoot "SHA256SUMS.txt"
Set-Content -Path $ChecksumPath -Value ($ChecksumLines -join "`n") -Encoding UTF8

$ExeSizeKB = [math]::Round((Get-Item (Join-Path $DistRoot "zalo-lite.exe")).Length / 1KB, 1)
$ZipSizeKB = [math]::Round((Get-Item $ZipPath).Length / 1KB, 1)
Write-Host ""
Write-Host "Done! Artifacts created in dist/:" -ForegroundColor Green
Write-Host "  - dist\zalo-lite.exe ($ExeSizeKB KB)"
Write-Host "  - dist\ZaloLite-Windows-x64-Portable.zip ($ZipSizeKB KB)"
Write-Host "  - dist\SHA256SUMS.txt"
