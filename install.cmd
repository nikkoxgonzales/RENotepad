@echo off
setlocal
set "PS_CMD="
where pwsh >nul 2>&1 && set "PS_CMD=pwsh"
if not defined PS_CMD where powershell >nul 2>&1 && set "PS_CMD=powershell"
if not defined PS_CMD (
  echo [RENotepad] Error: PowerShell is required to run the installer.
  exit /b 1
)
if exist "%~dp0install.ps1" goto :run_local
%PS_CMD% -NoProfile -ExecutionPolicy Bypass -Command "& ([ScriptBlock]::Create((irm 'https://raw.githubusercontent.com/nikkoxgonzales/RENotepad/main/install.ps1'))) %*"
exit /b %ERRORLEVEL%
:run_local
%PS_CMD% -NoProfile -ExecutionPolicy Bypass -File "%~dp0install.ps1" %*
exit /b %ERRORLEVEL%
