@echo off
chcp 65001 >nul
setlocal

if exist "%~dp0zalo-lite.exe" (
    start "" /d "%~dp0" "%~dp0zalo-lite.exe" %*
    exit /b 0
)

if exist "%~dp0dist\ZaloLite-Windows-x64\zalo-lite.exe" (
    start "" /d "%~dp0dist\ZaloLite-Windows-x64" "%~dp0dist\ZaloLite-Windows-x64\zalo-lite.exe" %*
    exit /b 0
)

if exist "%~dp0dist\zalo-lite.exe" (
    start "" /d "%~dp0dist" "%~dp0dist\zalo-lite.exe" %*
    exit /b 0
)

if exist "%~dp0target\release\zalo-lite.exe" (
    start "" /d "%~dp0target\release" "%~dp0target\release\zalo-lite.exe" %*
    exit /b 0
)

if exist "%LOCALAPPDATA%\ZaloLite\app\zalo-lite.exe" (
    start "" /d "%LOCALAPPDATA%\ZaloLite\app" "%LOCALAPPDATA%\ZaloLite\app\zalo-lite.exe" %*
    exit /b 0
)

echo Chua tim thay file chay zalo-lite.exe.
echo Dang khoi chay trinh cai dat tu dong (tai tu GitHub Releases hoac build)...
echo.
call "%~dp0install.bat"
