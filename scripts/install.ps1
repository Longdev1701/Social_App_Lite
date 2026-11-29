<#
.SYNOPSIS
    Cai dat Zalo Lite hoac Social Lite (All-in-One) vao Windows va tao shortcut Desktop / Start Menu.
#>
param(
    [ValidateSet("zalo", "social", "all")]
    [string]$App = "zalo",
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
$RootDir   = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path

function Install-Edition([hashtable]$Cfg) {
    $ExeName     = $Cfg.ExeName
    $PkgName     = $Cfg.PkgName
    $DisplayName = $Cfg.DisplayName
    $FolderName  = $Cfg.FolderName
    $RegName     = $Cfg.RegName
    $IconFile    = $Cfg.IconFile
    $StageFolder = $Cfg.StageFolder
    $HotkeyText  = $Cfg.HotkeyText
    $Description = $Cfg.Description

    $DownloadUrl = "https://github.com/$RepoOwner/$RepoName/releases/latest/download/$ExeName"
    $InstallDir  = Join-Path $env:LOCALAPPDATA "$FolderName\app"
    $TargetExe   = Join-Path $InstallDir $ExeName

    Write-Host "==============================================" -ForegroundColor Cyan
    Write-Host "  $DisplayName - Installer" -ForegroundColor Cyan
    Write-Host "==============================================" -ForegroundColor Cyan
    Write-Host ""

    $SourceExe = $null
    $SourceDll = $null

    $CandidateLocal  = Join-Path $RootDir $ExeName
    $CandidateTarget = Join-Path $RootDir "target\release\$ExeName"
    $CandidateDist   = Join-Path $RootDir "dist\$ExeName"

    if (-not $BuildFromSource -and -not $ForceDownload) {
        if (Test-Path $CandidateLocal) {
            $SourceExe = $CandidateLocal
            $MaybeDll = Join-Path $RootDir "WebView2Loader.dll"
            if (Test-Path $MaybeDll) { $SourceDll = $MaybeDll }
        } elseif (Test-Path $CandidateDist) {
            $SourceExe = $CandidateDist
            $MaybeDll = Join-Path $RootDir "dist\$StageFolder\WebView2Loader.dll"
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
            Write-Host "[*] Dang bien dich $PkgName tu ma nguon bang Cargo..." -ForegroundColor Yellow
            Push-Location $RootDir
            try {
                cargo build --release -p $PkgName
                if ($LASTEXITCODE -ne 0) { throw "Cargo build that bai." }
            } finally {
                Pop-Location
            }
            $SourceExe = $CandidateTarget
        } else {
            Write-Host "[*] Khong tim thay file $ExeName cuc bo." -ForegroundColor Yellow
            Write-Host "[*] Dang tai ban phat hanh moi nhat tu GitHub Releases..." -ForegroundColor Cyan
            $TempExe = Join-Path $env:TEMP "$PkgName-download.exe"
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
                        cargo build --release -p $PkgName
                        if ($LASTEXITCODE -ne 0) { throw "Cargo build that bai." }
                    } finally {
                        Pop-Location
                    }
                    $SourceExe = $CandidateTarget
                } else {
                    throw "Khong the tai $ExeName tu $DownloadUrl va may chua cai Rust/Cargo. Chi tiet: $($_.Exception.Message)"
                }
            }
        }
    }

    # Stop only this edition's running process (never touches the other edition!)
    $ProcName = [System.IO.Path]::GetFileNameWithoutExtension($ExeName)
    $Running = Get-Process -Name $ProcName -ErrorAction SilentlyContinue
    if ($Running) {
        Write-Host "[*] Dang dong tien trinh $DisplayName cu de cap nhat..." -ForegroundColor Yellow
        $Running | Stop-Process -Force
        Start-Sleep -Milliseconds 600
    }

    Write-Host "[*] Dang cai dat vao: $InstallDir" -ForegroundColor Cyan
    New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
    Copy-Item -Path $SourceExe -Destination $TargetExe -Force

    if ($SourceDll -and (Test-Path $SourceDll)) {
        Copy-Item -Path $SourceDll -Destination (Join-Path $InstallDir "WebView2Loader.dll") -Force
    }

    $IconSrc = Join-Path $RootDir $IconFile
    $IconDst = Join-Path $InstallDir $IconFile
    if (Test-Path $IconSrc) {
        Copy-Item -Path $IconSrc -Destination $IconDst -Force
    }

    Write-Host "[*] Dang tao shortcut Desktop va Start Menu..." -ForegroundColor Cyan
    $WshShell = New-Object -ComObject WScript.Shell
    $DesktopDir = [Environment]::GetFolderPath("Desktop")
    $StartMenuDir = Join-Path ([Environment]::GetFolderPath("Programs")) $DisplayName
    New-Item -ItemType Directory -Force -Path $StartMenuDir | Out-Null

    $ShortcutPaths = @(
        (Join-Path $DesktopDir "$DisplayName.lnk"),
        (Join-Path $StartMenuDir "$DisplayName.lnk")
    )

    foreach ($LnkPath in $ShortcutPaths) {
        $Shortcut = $WshShell.CreateShortcut($LnkPath)
        $Shortcut.TargetPath = $TargetExe
        $Shortcut.WorkingDirectory = $InstallDir
        $Shortcut.Description = $Description
        if (Test-Path $IconDst) {
            $Shortcut.IconLocation = $IconDst
        } else {
            $Shortcut.IconLocation = "$TargetExe,0"
        }
        $Shortcut.Save()
    }

    $EnableStartup = $AutoStart.IsPresent
    if (-not $Silent -and -not $AutoStart) {
        $Ans = Read-Host "Ban co muon bat Tu khoi dong $DisplayName cung Windows (chay an duoi khay he thong)? [Y/n]"
        if ($Ans -eq "" -or $Ans -match "^[Yy]") {
            $EnableStartup = $true
        }
    }

    if ($EnableStartup) {
        $RunKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
        Set-ItemProperty -Path $RunKey -Name $RegName -Value "`"$TargetExe`" --minimized"
        Write-Host "[+] Da bat tu khoi dong cung Windows ($RegName)." -ForegroundColor Green
    }

    Write-Host ""
    Write-Host "==============================================" -ForegroundColor Green
    Write-Host "  CAI DAT $DisplayName THANH CONG!" -ForegroundColor Green
    Write-Host "  - Shortcut Desktop: $DisplayName" -ForegroundColor Green
    Write-Host "  - Phim tat nhanh:   $HotkeyText" -ForegroundColor Green
    Write-Host "==============================================" -ForegroundColor Green

    if (-not $NoLaunch) {
        Write-Host "[*] Dang mo $DisplayName..." -ForegroundColor Cyan
        Start-Process -FilePath $TargetExe -WorkingDirectory $InstallDir
    }
}

$ZaloCfg = @{
    ExeName     = "zalo-lite.exe"
    PkgName     = "zalo-lite"
    DisplayName = "Zalo Lite"
    FolderName  = "ZaloLite"
    RegName     = "ZaloLite"
    IconFile    = "zalolite.ico"
    StageFolder = "ZaloLite-Windows-x64"
    HotkeyText  = "Alt + Z (Mo / An cua so)"
    Description = "Zalo Lite (Rust Edition) - Sieu tiet kiem RAM"
}

$SocialCfg = @{
    ExeName     = "social-lite.exe"
    PkgName     = "social-lite"
    DisplayName = "Social Lite"
    FolderName  = "SocialLite"
    RegName     = "SocialLite"
    IconFile    = "sociallite.ico"
    StageFolder = "SocialLite-Windows-x64"
    HotkeyText  = "Alt + X (Mo / An cua so) | Ctrl + 1/2/3/4 (Chuyen app)"
    Description = "Social Lite (Rust Edition) - Zalo, YouTube, Messenger & Facebook All-in-One"
}

switch ($App) {
    "zalo"   { Install-Edition $ZaloCfg }
    "social" { Install-Edition $SocialCfg }
    "all"    {
        Install-Edition $ZaloCfg
        Write-Host ""
        Install-Edition $SocialCfg
    }
}
