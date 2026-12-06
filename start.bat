@echo off
cd /d "%~dp0"
rem Starts the already built overlay as administrator (no rebuild).
net session >NUL 2>&1
if %errorlevel% neq 0 goto elevate
taskkill /F /IM InVision.exe >NUL 2>&1
start "" /D "%~dp0target\release" "%~dp0target\release\InVision.exe"
exit /b
:elevate
powershell -NoProfile -Command "Start-Process -FilePath '%~f0' -Verb RunAs"
exit /b
