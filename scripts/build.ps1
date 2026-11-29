<#
.SYNOPSIS
    Build & package both Zalo Lite and Social Lite (All-in-One) for Windows x64.
.DESCRIPTION
    Compiles both workspace release binaries with Cargo and packages standalone .exe files,
    Portable ZIPs, and combined SHA256SUMS.txt into dist/.
#>
param(
    [string]$Target = "",
    [switch]$SkipBuild
)

$ErrorActionPreference = "Stop"
$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
Set-Location $RepoRoot

$CargoBin = Join-Path $env:USERPROFILE ".cargo\bin"
if (Test-Path $CargoBin) {
    $env:PATH = "$CargoBin;$env:PATH"
}

if (-not $SkipBuild) {
    Write-Host "[1/3] Building Zalo Lite & Social Lite (release workspace)..." -ForegroundColor Cyan
    if ($Target) {
        cargo build --release --workspace --target $Target
    } else {
        cargo build --release --workspace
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

$DistRoot = Join-Path $RepoRoot "dist"
New-Item -ItemType Directory -Force -Path $DistRoot | Out-Null

$IsMsvc = $Target -match "msvc"

function Copy-LoaderDllIfNeeded([string]$ExePath, [string]$DestDir) {
    if ($IsMsvc) { return }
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
            Copy-Item $LoaderDll (Join-Path $DestDir "WebView2Loader.dll") -Force
            Write-Host "  Included WebView2Loader.dll (dynamic link detected)" -ForegroundColor Yellow
        }
    }
}

function Stage-Edition(
    [string]$ExeName,
    [string]$StageName,
    [string]$ZipName,
    [string[]]$RootFiles
) {
    $ExePath = Join-Path $ReleaseDir $ExeName
    if (-not (Test-Path $ExePath)) {
        throw "Built binary not found at: $ExePath"
    }

    $StageDir = Join-Path $DistRoot $StageName
    $ZipPath  = Join-Path $DistRoot $ZipName

    if (Test-Path $StageDir) { Remove-Item -Recurse -Force $StageDir }
    if (Test-Path $ZipPath)  { Remove-Item -Force $ZipPath }
    New-Item -ItemType Directory -Force -Path $StageDir | Out-Null
    New-Item -ItemType Directory -Force -Path (Join-Path $StageDir "scripts") | Out-Null

    Copy-Item $ExePath (Join-Path $StageDir $ExeName) -Force
    Copy-Item $ExePath (Join-Path $DistRoot $ExeName) -Force
    Copy-LoaderDllIfNeeded $ExePath $StageDir

    foreach ($File in $RootFiles) {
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

    $Now = Get-Date
    Get-ChildItem -Path $StageDir -Recurse -File | ForEach-Object {
        if ($_.LastWriteTime.Year -lt 1980 -or $_.LastWriteTime.Year -gt 2099) {
            $_.LastWriteTime = $Now
        }
    }
    Compress-Archive -Path (Join-Path $StageDir "*") -DestinationPath $ZipPath -CompressionLevel Optimal -Force
}

Write-Host "[2/3] Staging portable packages for both editions..." -ForegroundColor Cyan
Stage-Edition `
    -ExeName "zalo-lite.exe" `
    -StageName "ZaloLite-Windows-x64" `
    -ZipName "ZaloLite-Windows-x64-Portable.zip" `
    -RootFiles @("zalolite.ico", "install.bat", "run.bat", "update.bat", "uninstall.bat", "LICENSE", "README.md")

Stage-Edition `
    -ExeName "social-lite.exe" `
    -StageName "SocialLite-Windows-x64" `
    -ZipName "SocialLite-Windows-x64-Portable.zip" `
    -RootFiles @("sociallite.ico", "install-social.bat", "run-social.bat", "update.bat", "uninstall-social.bat", "LICENSE", "README.md")

Write-Host "[3/3] Generating SHA256SUMS.txt..." -ForegroundColor Cyan
$Artifacts = @(
    "zalo-lite.exe",
    "ZaloLite-Windows-x64-Portable.zip",
    "social-lite.exe",
    "SocialLite-Windows-x64-Portable.zip"
)
$ChecksumLines = @()
foreach ($Artifact in $Artifacts) {
    $Path = Join-Path $DistRoot $Artifact
    $Hash = (Get-FileHash -Path $Path -Algorithm SHA256).Hash.ToLowerInvariant()
    $ChecksumLines += "$Hash  $Artifact"
}
$ChecksumPath = Join-Path $DistRoot "SHA256SUMS.txt"
Set-Content -Path $ChecksumPath -Value ($ChecksumLines -join "`n") -Encoding UTF8

Write-Host ""
Write-Host "Done! Artifacts created in dist/:" -ForegroundColor Green
foreach ($Artifact in $Artifacts) {
    $SizeKB = [math]::Round((Get-Item (Join-Path $DistRoot $Artifact)).Length / 1KB, 1)
    Write-Host "  - dist\$Artifact ($SizeKB KB)"
}
Write-Host "  - dist\SHA256SUMS.txt"
