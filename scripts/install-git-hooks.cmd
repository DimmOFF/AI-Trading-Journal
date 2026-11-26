@echo off
rem Makes commits keep the version in Cargo.toml/Cargo.lock in step: a patch
rem is bumped automatically, a feature or a breaking change takes the version
rem set by hand (scripts\git-hooks\pre-commit and commit-msg). Run once per clone.
setlocal
cd /d "%~dp0.." || exit /b 1
git config core.hooksPath scripts/git-hooks
if errorlevel 1 exit /b 1
echo Git hooks installed: patch bumps are automatic, feat and breaking need a version in Cargo.toml.
