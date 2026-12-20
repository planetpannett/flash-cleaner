@echo off
rem Builds Flash Cleaner (release) and its installer:
rem   installer\FlashCleaner-Setup-<version>.exe   (the wizard installer)
rem Run "build-release.bat msi" to also make the old .msi (needs the .NET SDK for WiX).
setlocal
cd /d "%~dp0.."

echo === Building Flash Cleaner and Setup (release) ===
rem A copy of Flash Cleaner left open locks target\release\flash-cleaner.exe, so the build
rem can't replace it. Windows still lets a running program be renamed, so move it aside first.
for %%F in (flash-cleaner flash-cleaner-setup) do (
  if exist "target\release\%%F.exe" (
    del /f /q "target\release\%%F.old.exe" >nul 2>nul
    ren "target\release\%%F.exe" "%%F.old.exe" >nul 2>nul
  )
)
cargo build --release
if errorlevel 1 (
  echo.
  echo BUILD FAILED - copy the errors above and send them to Claude.
  pause
  exit /b 1
)

for /f "tokens=3 delims= " %%v in ('findstr /b /c:"version = " Cargo.toml') do set VER=%%~v
if "%VER%"=="" set VER=1.1.0

echo.
echo === Making FlashCleaner-Setup-%VER%.exe ===
rem Setup + the app + the app's length + "FCSETUP1" (Setup reads the app back out of itself).
set "OUT=%CD%\installer\FlashCleaner-Setup-%VER%.exe"
powershell -NoProfile -ExecutionPolicy Bypass -Command ^
  "$s=[IO.File]::ReadAllBytes('target\release\flash-cleaner-setup.exe'); $a=[IO.File]::ReadAllBytes('target\release\flash-cleaner.exe'); $f=[IO.File]::Create($env:OUT); $f.Write($s,0,$s.Length); $f.Write($a,0,$a.Length); $f.Write([BitConverter]::GetBytes([UInt64]$a.Length),0,8); $m=[Text.Encoding]::ASCII.GetBytes('FCSETUP1'); $f.Write($m,0,8); $f.Close()"
if errorlevel 1 (
  echo.
  echo MAKING SETUP FAILED - copy the errors above and send them to Claude.
  pause
  exit /b 1
)

if /i not "%~1"=="msi" goto done

echo.
echo === Making the .msi too ===
rem Uses its own copy of WiX Toolset 5 (in installer\.wix).
set "WIX=%~dp0.wix\wix.exe"
if not exist "%WIX%" (
  where dotnet >nul 2>nul
  if errorlevel 1 (
    echo The .NET SDK isn't installed, so the .msi can't be made.
    echo Install it with:  winget install Microsoft.DotNet.SDK.8
    goto done
  )
  echo Installing WiX Toolset 5 for this project...
  dotnet tool install wix --version 5.0.2 --tool-path "%~dp0.wix"
)
pushd installer
"%WIX%" build FlashCleaner.wxs -arch x64 -d Version=%VER% -o "FlashCleaner-%VER%-x64.msi"
if errorlevel 1 echo MSI BUILD FAILED - copy the errors above and send them to Claude.
popd

:done
echo.
echo Done:
echo   Program:   %CD%\target\release\flash-cleaner.exe
echo   Installer: %OUT%
start "" "%CD%\installer"
pause
