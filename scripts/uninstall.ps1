<#
.SYNOPSIS
    Go cai dat Zalo Lite hoac Social Lite khoi Windows mot cach doc lap.
#>
param(
    [ValidateSet("zalo", "social", "all")]
    [string]$App = "zalo",
    [switch]$RemoveUserData,
    [switch]$Silent
)

$ErrorActionPreference = "SilentlyContinue"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8

function Uninstall-Edition([hashtable]$Cfg) {
    $ProcName    = $Cfg.ProcName
    $DisplayName = $Cfg.DisplayName
    $FolderName  = $Cfg.FolderName
    $RegName     = $Cfg.RegName

    Write-Host "==============================================" -ForegroundColor Yellow
    Write-Host "  $DisplayName - Uninstaller" -ForegroundColor Yellow
    Write-Host "==============================================" -ForegroundColor Yellow
    Write-Host ""

    $Running = Get-Process -Name $ProcName -ErrorAction SilentlyContinue
    if ($Running) {
        Write-Host "[*] Dang dong $DisplayName..." -ForegroundColor Cyan
        $Running | Stop-Process -Force
        Start-Sleep -Milliseconds 600
    }

    $RunKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
    if (Get-ItemProperty -Path $RunKey -Name $RegName -ErrorAction SilentlyContinue) {
        Remove-ItemProperty -Path $RunKey -Name $RegName -ErrorAction SilentlyContinue
        Write-Host "[+] Da tat tu khoi dong cung Windows ($RegName)." -ForegroundColor Green
    }

    $DesktopLnk = Join-Path ([Environment]::GetFolderPath("Desktop")) "$DisplayName.lnk"
    $StartMenuDir = Join-Path ([Environment]::GetFolderPath("Programs")) $DisplayName
    if (Test-Path $DesktopLnk) { Remove-Item -Force $DesktopLnk }
    if (Test-Path $StartMenuDir) { Remove-Item -Recurse -Force $StartMenuDir }
    Write-Host "[+] Da xoa shortcut Desktop & Start Menu." -ForegroundColor Green

    $AppDir = Join-Path $env:LOCALAPPDATA "$FolderName\app"
    if (Test-Path $AppDir) {
        Remove-Item -Recurse -Force $AppDir
        Write-Host "[+] Da xoa thu muc ung dung: $AppDir" -ForegroundColor Green
    }

    $UserDataDir = Join-Path $env:LOCALAPPDATA "$FolderName\UserData"
    $DeleteData = $RemoveUserData.IsPresent
    if (-not $Silent -and -not $RemoveUserData -and (Test-Path $UserDataDir)) {
        $Ans = Read-Host "Ban co muon xoa luon du lieu dang nhap & cache tai $UserDataDir? [y/N]"
        if ($Ans -match "^[Yy]") {
            $DeleteData = $true
        }
    }

    if ($DeleteData -and (Test-Path $UserDataDir)) {
        Remove-Item -Recurse -Force $UserDataDir
        $BaseDir = Join-Path $env:LOCALAPPDATA $FolderName
        if ((Test-Path $BaseDir) -and -not (Get-ChildItem $BaseDir)) {
            Remove-Item -Force $BaseDir
        }
        Write-Host "[+] Da xoa du lieu dang nhap & cache." -ForegroundColor Green
    }

    Write-Host ""
    Write-Host "Go cai dat $DisplayName hoan tat!" -ForegroundColor Green
}

$ZaloCfg = @{
    ProcName    = "zalo-lite"
    DisplayName = "Zalo Lite"
    FolderName  = "ZaloLite"
    RegName     = "ZaloLite"
}

$SocialCfg = @{
    ProcName    = "social-lite"
    DisplayName = "Social Lite"
    FolderName  = "SocialLite"
    RegName     = "SocialLite"
}

switch ($App) {
    "zalo"   { Uninstall-Edition $ZaloCfg }
    "social" { Uninstall-Edition $SocialCfg }
    "all"    {
        Uninstall-Edition $ZaloCfg
        Write-Host ""
        Uninstall-Edition $SocialCfg
    }
}
