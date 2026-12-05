@echo off
cd /d "%~dp0"
powershell -ExecutionPolicy Bypass -File "%~dp0build.ps1" -Mode all
pause
