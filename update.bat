@echo off
chcp 65001 >nul
setlocal
echo ==============================================
echo   Zalo Lite & Social Lite - Cap nhat tu GitHub
echo ==============================================
echo.

if exist "%~dp0.git" (
    where git >nul 2>&1
    if not errorlevel 1 (
        echo [*] Dang keo ma nguon moi nhat tu GitHub ^(git pull^)...
        git -C "%~dp0" pull --ff-only
        echo.
    )
)

set HAS_ZALO=0
set HAS_SOCIAL=0
if exist "%LOCALAPPDATA%\ZaloLite\app\zalo-lite.exe" set HAS_ZALO=1
if exist "%LOCALAPPDATA%\SocialLite\app\social-lite.exe" set HAS_SOCIAL=1

if "%HAS_ZALO%"=="1" if "%HAS_SOCIAL%"=="1" (
    set TARGET_APP=all
) else if "%HAS_SOCIAL%"=="1" (
    set TARGET_APP=social
) else (
    set TARGET_APP=zalo
)

echo [*] Dang tai va cap nhat ban phat hanh moi nhat (%TARGET_APP%) tu GitHub Releases...
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\install.ps1" -App %TARGET_APP% -ForceDownload -Silent
echo.
pause
