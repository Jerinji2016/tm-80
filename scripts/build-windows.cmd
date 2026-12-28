@echo off
rem Builds dist\TM-80.exe on a Windows PC. On a Mac, use build-windows.sh.
rem Needs Rust from https://rustup.rs, with the Visual Studio C++ Build Tools
rem that its installer offers to add.
setlocal
cd /d "%~dp0.." || exit /b 1

rem Rust may be installed but not yet on the path of an older window.
set "PATH=%PATH%;%USERPROFILE%\.cargo\bin"
where cargo >nul 2>nul
if errorlevel 1 (
  echo Rust was not found. Install it from https://rustup.rs and try again. 1>&2
  exit /b 1
)

cargo build --release -p tm80 --target-dir target
if errorlevel 1 exit /b 1

if not exist dist mkdir dist
copy /y target\release\tm80.exe dist\TM-80.exe >nul
if errorlevel 1 (
  echo Could not replace dist\TM-80.exe. If TM-80 is running, quit it and try again. 1>&2
  exit /b 1
)
copy /y crates\tm80-core\data\SCOWL-LICENSE.txt dist\ >nul
if errorlevel 1 exit /b 1
echo Built dist\TM-80.exe
