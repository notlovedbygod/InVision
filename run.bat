@echo off
cd /d "%~dp0"
rem Valorant runs as administrator; the overlay must too, or Windows hides the game keys from it.
net session >NUL 2>&1
if %errorlevel% neq 0 goto elevate
set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
where cargo >NUL 2>NUL || (echo Rust/cargo not found. & pause & exit /b 1)
taskkill /F /IM InVision.exe >NUL 2>&1
cargo build --release || (pause & exit /b 1)
powershell -NoProfile -Command "$s=(New-Object -ComObject WScript.Shell).CreateShortcut([Environment]::GetFolderPath('Programs')+'\InVision.lnk'); $s.TargetPath='%~dp0target\release\InVision.exe'; $s.WorkingDirectory='%~dp0target\release'; $s.Save()"
start "" /D "%~dp0target\release" "%~dp0target\release\InVision.exe"
echo InVision started.
timeout /t 3 >NUL
exit /b
:elevate
powershell -NoProfile -Command "Start-Process -FilePath '%~f0' -Verb RunAs"
exit /b
