<#
.SYNOPSIS
    Go cai dat Zalo Lite (Rust Edition) khoi Windows.
#>
param(
    [switch]$RemoveUserData,
    [switch]$Silent
)

$ErrorActionPreference = "SilentlyContinue"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8

Write-Host "==============================================" -ForegroundColor Yellow
Write-Host "  Zalo Lite (Rust Edition) - Uninstaller" -ForegroundColor Yellow
Write-Host "==============================================" -ForegroundColor Yellow
Write-Host ""

# 1. Stop running process
$Running = Get-Process -Name "zalo-lite" -ErrorAction SilentlyContinue
if ($Running) {
    Write-Host "[*] Dang dong Zalo Lite..." -ForegroundColor Cyan
    $Running | Stop-Process -Force
    Start-Sleep -Milliseconds 600
}

# 2. Remove Startup registry entry
$RunKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
if (Get-ItemProperty -Path $RunKey -Name "ZaloLite" -ErrorAction SilentlyContinue) {
    Remove-ItemProperty -Path $RunKey -Name "ZaloLite" -ErrorAction SilentlyContinue
    Write-Host "[+] Da tat tu khoi dong cung Windows." -ForegroundColor Green
}

# 3. Remove shortcuts
$DesktopLnk = Join-Path ([Environment]::GetFolderPath("Desktop")) "Zalo Lite.lnk"
$StartMenuDir = Join-Path ([Environment]::GetFolderPath("Programs")) "Zalo Lite"

if (Test-Path $DesktopLnk) { Remove-Item -Force $DesktopLnk }
if (Test-Path $StartMenuDir) { Remove-Item -Recurse -Force $StartMenuDir }
Write-Host "[+] Da xoa shortcut Desktop & Start Menu." -ForegroundColor Green

# 4. Remove app binaries
$AppDir = Join-Path $env:LOCALAPPDATA "ZaloLite\app"
if (Test-Path $AppDir) {
    Remove-Item -Recurse -Force $AppDir
    Write-Host "[+] Da xoa thu muc ung dung: $AppDir" -ForegroundColor Green
}

# 5. Optionally remove saved login session / WebView2 cache
$UserDataDir = Join-Path $env:LOCALAPPDATA "ZaloLite\UserData"
$DeleteData = $RemoveUserData.IsPresent
if (-not $Silent -and -not $RemoveUserData -and (Test-Path $UserDataDir)) {
    $Ans = Read-Host "Ban co muon xoa luon du lieu dang nhap & cache Zalo tai $UserDataDir? [y/N]"
    if ($Ans -match "^[Yy]") {
        $DeleteData = $true
    }
}

if ($DeleteData -and (Test-Path $UserDataDir)) {
    Remove-Item -Recurse -Force $UserDataDir
    $BaseDir = Join-Path $env:LOCALAPPDATA "ZaloLite"
    if ((Test-Path $BaseDir) -and -not (Get-ChildItem $BaseDir)) {
        Remove-Item -Force $BaseDir
    }
    Write-Host "[+] Da xoa du lieu dang nhap & cache." -ForegroundColor Green
}

Write-Host ""
Write-Host "Go cai dat Zalo Lite hoan tat!" -ForegroundColor Green
