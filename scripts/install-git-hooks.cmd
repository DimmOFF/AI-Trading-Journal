@echo off
rem Makes every commit bump the patch version in Cargo.toml/Cargo.lock
rem (scripts\git-hooks\pre-commit). Run once per clone.
setlocal
cd /d "%~dp0.." || exit /b 1
git config core.hooksPath scripts/git-hooks
if errorlevel 1 exit /b 1
echo Git hooks installed: every commit bumps the patch version.
