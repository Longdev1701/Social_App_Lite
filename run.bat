@echo off
chcp 65001 >nul
setlocal

if exist "%~dp0zalo-lite.exe" (
    start "" "%~dp0zalo-lite.exe" %*
    exit /b 0
)

if exist "%~dp0dist\zalo-lite.exe" (
    start "" "%~dp0dist\zalo-lite.exe" %*
    exit /b 0
)

if exist "%~dp0target\release\zalo-lite.exe" (
    start "" "%~dp0target\release\zalo-lite.exe" %*
    exit /b 0
)

if exist "%LOCALAPPDATA%\ZaloLite\app\zalo-lite.exe" (
    start "" "%LOCALAPPDATA%\ZaloLite\app\zalo-lite.exe" %*
    exit /b 0
)

echo Chua tim thay file chay zalo-lite.exe.
echo Dang khoi chay trinh cai dat tu dong (tai tu GitHub Releases hoac build)...
echo.
call "%~dp0install.bat"
