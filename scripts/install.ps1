<#
.SYNOPSIS
    Cai dat Zalo Lite (Rust Edition) vao Windows va tao shortcut Desktop / Start Menu.
#>
param(
    [switch]$BuildFromSource,
    [switch]$ForceDownload,
    [switch]$AutoStart,
    [switch]$NoLaunch,
    [switch]$Silent
)

$ErrorActionPreference = "Stop"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8

$RepoOwner = "Longdev1701"
$RepoName  = "Zalo_lite_save_ram"
$DownloadUrl = "https://github.com/$RepoOwner/$RepoName/releases/latest/download/zalo-lite.exe"

$RootDir = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$InstallDir = Join-Path $env:LOCALAPPDATA "ZaloLite\app"
$TargetExe  = Join-Path $InstallDir "zalo-lite.exe"

Write-Host "==============================================" -ForegroundColor Cyan
Write-Host "  Zalo Lite (Rust Edition) - Installer" -ForegroundColor Cyan
Write-Host "==============================================" -ForegroundColor Cyan
Write-Host ""

# 1. Locate or obtain zalo-lite.exe
$SourceExe = $null
$SourceDll = $null

$CandidateLocal   = Join-Path $RootDir "zalo-lite.exe"
$CandidateTarget  = Join-Path $RootDir "target\release\zalo-lite.exe"
$CandidateDist    = Join-Path $RootDir "dist\zalo-lite.exe"

if (-not $BuildFromSource -and -not $ForceDownload) {
    if (Test-Path $CandidateLocal) {
        $SourceExe = $CandidateLocal
        $MaybeDll = Join-Path $RootDir "WebView2Loader.dll"
        if (Test-Path $MaybeDll) { $SourceDll = $MaybeDll }
    } elseif (Test-Path $CandidateDist) {
        $SourceExe = $CandidateDist
        $MaybeDll = Join-Path $RootDir "dist\ZaloLite-Windows-x64\WebView2Loader.dll"
        if (Test-Path $MaybeDll) { $SourceDll = $MaybeDll }
    } elseif (Test-Path $CandidateTarget) {
        $SourceExe = $CandidateTarget
    }
}

if (-not $SourceExe) {
    $CargoBin = Join-Path $env:USERPROFILE ".cargo\bin"
    if (Test-Path $CargoBin) { $env:PATH = "$CargoBin;$env:PATH" }
    $HasCargo = $null -ne (Get-Command cargo -ErrorAction SilentlyContinue)

    if ($BuildFromSource) {
        if (-not $HasCargo) {
            throw "Khong tim thay Rust/Cargo. Vui long cai Rust tai https://rustup.rs hoac bo co -BuildFromSource."
        }
        Write-Host "[*] Dang bien dich tu ma nguon bang Cargo..." -ForegroundColor Yellow
        Push-Location $RootDir
        try {
            cargo build --release
            if ($LASTEXITCODE -ne 0) { throw "Cargo build that bai." }
        } finally {
            Pop-Location
        }
        $SourceExe = $CandidateTarget
    } else {
        Write-Host "[*] Khong tim thay file zalo-lite.exe cuc bo." -ForegroundColor Yellow
        Write-Host "[*] Dang tai ban phat hanh moi nhat tu GitHub Releases..." -ForegroundColor Cyan
        $TempExe = Join-Path $env:TEMP "zalo-lite-download.exe"
        try {
            [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
            Invoke-WebRequest -Uri $DownloadUrl -OutFile $TempExe -UseBasicParsing
            $SourceExe = $TempExe
            Write-Host "[+] Tai thanh cong tu GitHub Releases!" -ForegroundColor Green
        } catch {
            if ($HasCargo -and (Test-Path (Join-Path $RootDir "Cargo.toml"))) {
                Write-Host "[!] Khong tai duoc tu GitHub Releases ($($_.Exception.Message))." -ForegroundColor Yellow
                Write-Host "[*] Chuyen sang bien dich cuc bo bang Cargo..." -ForegroundColor Cyan
                Push-Location $RootDir
                try {
                    cargo build --release
                    if ($LASTEXITCODE -ne 0) { throw "Cargo build that bai." }
                } finally {
                    Pop-Location
                }
                $SourceExe = $CandidateTarget
            } else {
                throw "Khong the tai zalo-lite.exe tu $DownloadUrl va may chua cai Rust/Cargo. Chi tiet: $($_.Exception.Message)"
            }
        }
    }
}

# 2. Stop running instances so file can be updated cleanly
$Running = Get-Process -Name "zalo-lite" -ErrorAction SilentlyContinue
if ($Running) {
    Write-Host "[*] Dang dong tien trinh Zalo Lite cu de cap nhat..." -ForegroundColor Yellow
    $Running | Stop-Process -Force
    Start-Sleep -Milliseconds 600
}

# 3. Copy files to %LOCALAPPDATA%\ZaloLite\app
Write-Host "[*] Dang cai dat vao: $InstallDir" -ForegroundColor Cyan
New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
Copy-Item -Path $SourceExe -Destination $TargetExe -Force

if ($SourceDll -and (Test-Path $SourceDll)) {
    Copy-Item -Path $SourceDll -Destination (Join-Path $InstallDir "WebView2Loader.dll") -Force
}

$IconSrc = Join-Path $RootDir "zalolite.ico"
$IconDst = Join-Path $InstallDir "zalolite.ico"
if (Test-Path $IconSrc) {
    Copy-Item -Path $IconSrc -Destination $IconDst -Force
}

# 4. Create Desktop & Start Menu shortcuts
Write-Host "[*] Dang tao shortcut Desktop va Start Menu..." -ForegroundColor Cyan
$WshShell = New-Object -ComObject WScript.Shell

$DesktopDir = [Environment]::GetFolderPath("Desktop")
$StartMenuDir = Join-Path ([Environment]::GetFolderPath("Programs")) "Zalo Lite"
New-Item -ItemType Directory -Force -Path $StartMenuDir | Out-Null

$ShortcutPaths = @(
    (Join-Path $DesktopDir "Zalo Lite.lnk"),
    (Join-Path $StartMenuDir "Zalo Lite.lnk")
)

foreach ($LnkPath in $ShortcutPaths) {
    $Shortcut = $WshShell.CreateShortcut($LnkPath)
    $Shortcut.TargetPath = $TargetExe
    $Shortcut.WorkingDirectory = $InstallDir
    $Shortcut.Description = "Zalo Lite (Rust Edition) - Sieu tiet kiem RAM"
    if (Test-Path $IconDst) {
        $Shortcut.IconLocation = $IconDst
    } else {
        $Shortcut.IconLocation = "$TargetExe,0"
    }
    $Shortcut.Save()
}

# 5. Optional Windows Auto-Start
$EnableStartup = $AutoStart.IsPresent
if (-not $Silent -and -not $AutoStart) {
    $Ans = Read-Host "Ban co muon bat Tu khoi dong cung Windows (chay an duoi khay he thong)? [Y/n]"
    if ($Ans -eq "" -or $Ans -match "^[Yy]") {
        $EnableStartup = $true
    }
}

if ($EnableStartup) {
    $RunKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
    Set-ItemProperty -Path $RunKey -Name "ZaloLite" -Value "`"$TargetExe`" --minimized"
    Write-Host "[+] Da bat tu khoi dong cung Windows." -ForegroundColor Green
}

Write-Host ""
Write-Host "==============================================" -ForegroundColor Green
Write-Host "  CAI DAT THANH CONG!" -ForegroundColor Green
Write-Host "  - Shortcut Desktop: Zalo Lite" -ForegroundColor Green
Write-Host "  - Phim tat nhanh:   Alt + Z (Mo / An cua so)" -ForegroundColor Green
Write-Host "==============================================" -ForegroundColor Green

if (-not $NoLaunch) {
    Write-Host "[*] Dang mo Zalo Lite..." -ForegroundColor Cyan
    Start-Process -FilePath $TargetExe -WorkingDirectory $InstallDir
}
