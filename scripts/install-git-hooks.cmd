@echo off
rem Makes every commit bump the version in Cargo.toml/Cargo.lock by the
rem Conventional Commits type of its message (scripts\git-hooks\commit-msg).
rem Run once per clone.
setlocal
cd /d "%~dp0.." || exit /b 1
git config core.hooksPath scripts/git-hooks
if errorlevel 1 exit /b 1
echo Git hooks installed: commits bump the version by their type.
