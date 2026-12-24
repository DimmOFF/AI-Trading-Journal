@echo off
rem Builds the Windows release exe with the embedded web UI:
rem   dist\windows\TradingJournalX.exe
rem Needs Node.js/npm and the Rust MSVC toolchain in PATH.
setlocal
cd /d "%~dp0.." || exit /b 1

pushd "web" || exit /b 1
if exist package-lock.json (call npm ci) else (call npm install)
if errorlevel 1 exit /b 1
call npm run build
if errorlevel 1 exit /b 1
popd

cargo build --release
if errorlevel 1 exit /b 1

if not exist "dist\windows" mkdir "dist\windows"
copy /y "target\release\TradingJournalX.exe" "dist\windows\TradingJournalX.exe" >nul
if errorlevel 1 exit /b 1

echo Built dist\windows\TradingJournalX.exe
