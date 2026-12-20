@echo off
setlocal
if /i not "%~1"=="--console" (
  "%ComSpec%" /d /k call "%~f0" --console
  exit /b
)
title Nautilo
cd /d "%~dp0"

where node.exe >nul 2>&1
if errorlevel 1 (
  echo Node.js was not found. Install Node.js and open this launcher again.
  goto failed
)
echo Starting Nautilo with Rune and Rust...
node "scripts\dev-rune.mjs"
set "NAUTILO_LAUNCH_EXIT=%ERRORLEVEL%"
if not "%NAUTILO_LAUNCH_EXIT%"=="0" goto failed
exit /b 0

:failed
echo.
echo Nautilo could not start. The error is shown above.
pause
exit /b 1

