<#
.SYNOPSIS
  One-click setup for DepylerPlus on Windows.
  Builds depyler-engine in release mode, places depyler-engine.exe in the repo root,
  and launches the interactive directory prompt.
#>
param(
    [switch]$NoLaunch
)

$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot

Write-Host "============================================================" -ForegroundColor Cyan
Write-Host "  DepylerPlus — One-Click Setup (Windows)" -ForegroundColor Cyan
Write-Host "============================================================" -ForegroundColor Cyan

# Locate Cargo / Rust
$cargo = Get-Command cargo -ErrorAction SilentlyContinue
if (-not $cargo) {
    $candidates = @(
        @{ Bin = "$env:USERPROFILE\.cargo\bin"; CargoHome = $null; RustupHome = $null },
        @{ Bin = "$env:LOCALAPPDATA\CodeCompilers\toolchains\rust\default\cargo\bin"; CargoHome = "$env:LOCALAPPDATA\CodeCompilers\toolchains\rust\default\cargo"; RustupHome = "$env:LOCALAPPDATA\CodeCompilers\toolchains\rust\default\rustup" }
    )
    foreach ($c in $candidates) {
        if (Test-Path (Join-Path $c.Bin "cargo.exe")) {
            if ($c.CargoHome)  { $env:CARGO_HOME  = $c.CargoHome }
            if ($c.RustupHome) { $env:RUSTUP_HOME = $c.RustupHome }
            $env:PATH = "$($c.Bin);$env:PATH"
            $cargo = Get-Command cargo -ErrorAction SilentlyContinue
            break
        }
    }
}

if (-not $cargo) {
    Write-Host "`nRust / Cargo not found. Install Rust from https://rustup.rs and re-run setup.ps1." -ForegroundColor Yellow
    exit 1
}

Write-Host "Building depyler-engine (release)..." -ForegroundColor Green
& cargo build --release -p depyler-engine
if ($LASTEXITCODE -ne 0) {
    Write-Host "Build failed." -ForegroundColor Red
    exit $LASTEXITCODE
}

$targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $PSScriptRoot "target" }
$builtExe = Join-Path $targetDir "release\depyler-engine.exe"
$rootExe  = Join-Path $PSScriptRoot "depyler-engine.exe"
Copy-Item -Force $builtExe $rootExe

Write-Host "`nReady! Standalone binary saved to: $rootExe" -ForegroundColor Green
Write-Host "You can double-click Launch-DepylerPlus.bat or depyler-engine.exe anytime.`n"

if (-not $NoLaunch) {
    & $rootExe
}
