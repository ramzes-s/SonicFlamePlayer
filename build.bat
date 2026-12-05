@echo off
cd /d "%~dp0"
node scripts\build.mjs %*
if "%~1"=="" pause
