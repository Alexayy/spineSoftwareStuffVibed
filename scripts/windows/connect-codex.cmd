@echo off
setlocal
cd /d "%~dp0"
where codex >nul 2>&1
if errorlevel 1 goto config
call codex mcp get luma >nul 2>&1
if not errorlevel 1 (
  echo Codex already has a server named luma. No changes were made.
  goto config
)
call codex mcp add luma -- "%CD%\luma-mcp.exe" --stdio --workspace "%CD%\Workspace"
if errorlevel 1 goto config
echo Start a fresh Codex session and ask it to animate Beacon.rigproj with Luma.
pause
exit /b 0

:config
echo You can also add the following block to your Codex config.toml.
echo Replace an existing luma block only if you want to change that connection.
echo.
"%CD%\luma-mcp.exe" --codex-config --workspace "%CD%\Workspace"
pause
