@echo off
setlocal EnableExtensions
title DepylerPlus — Python to Rust Transpiler
cd /d "%~dp0"

set "BIN="
if exist "%~dp0depyler-engine.exe" set "BIN=%~dp0depyler-engine.exe"
if not defined BIN if exist "%~dp0target\release\depyler-engine.exe" set "BIN=%~dp0target\release\depyler-engine.exe"
if not defined BIN if exist "%~dp0target\debug\depyler-engine.exe" set "BIN=%~dp0target\debug\depyler-engine.exe"

if not defined BIN (
    echo ============================================================
    echo   DepylerPlus — First-Time One-Click Setup
    echo ============================================================
    echo.
    set "CARGO_BIN="
    where cargo >nul 2>&1 && set "CARGO_BIN=cargo"
    if not defined CARGO_BIN if exist "%USERPROFILE%\.cargo\bin\cargo.exe" (
        set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
        set "CARGO_BIN=cargo"
    )
    if not defined CARGO_BIN if exist "%LOCALAPPDATA%\CodeCompilers\toolchains\rust\default\cargo\bin\cargo.exe" (
        set "CARGO_HOME=%LOCALAPPDATA%\CodeCompilers\toolchains\rust\default\cargo"
        set "RUSTUP_HOME=%LOCALAPPDATA%\CodeCompilers\toolchains\rust\default\rustup"
        set "PATH=%CARGO_HOME%\bin;%PATH%"
        set "CARGO_BIN=cargo"
    )
    if not defined CARGO_BIN (
        echo Rust / Cargo was not found on this machine.
        echo Install Rust in one step from: https://rustup.rs
        echo Then double-click Launch-DepylerPlus.bat again.
        echo.
        pause
        exit /b 1
    )
    echo Building DepylerPlus ^(one-time release build^)...
    cargo build --release -p depyler-engine
    if errorlevel 1 (
        echo.
        echo Build failed. See error details above.
        pause
        exit /b 1
    )
    if exist "%~dp0target\release\depyler-engine.exe" (
        copy /Y "%~dp0target\release\depyler-engine.exe" "%~dp0depyler-engine.exe" >nul
        set "BIN=%~dp0depyler-engine.exe"
    )
)

if not defined BIN (
    echo Could not locate depyler-engine.exe after build.
    pause
    exit /b 1
)

"%BIN%"
if errorlevel 1 pause
endlocal
