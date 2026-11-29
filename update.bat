@echo off
chcp 65001 >nul
echo ==============================================
echo   Zalo Lite (Rust Edition) - Cap nhat tu GitHub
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

echo [*] Dang tai va cai dat ban phat hanh moi nhat tu GitHub Releases...
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\install.ps1" -ForceDownload -Silent
echo.
pause
