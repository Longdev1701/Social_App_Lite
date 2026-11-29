@echo off
chcp 65001 >nul
setlocal

if exist "%~dp0social-lite.exe" (
    start "" "%~dp0social-lite.exe" %*
    exit /b 0
)

if exist "%~dp0dist\social-lite.exe" (
    start "" "%~dp0dist\social-lite.exe" %*
    exit /b 0
)

if exist "%~dp0target\release\social-lite.exe" (
    start "" "%~dp0target\release\social-lite.exe" %*
    exit /b 0
)

if exist "%LOCALAPPDATA%\SocialLite\app\social-lite.exe" (
    start "" "%LOCALAPPDATA%\SocialLite\app\social-lite.exe" %*
    exit /b 0
)

echo Chua tim thay file chay social-lite.exe.
echo Dang khoi chay trinh cai dat tu dong (tai tu GitHub Releases hoac build)...
echo.
call "%~dp0install-social.bat"
