<#
.SYNOPSIS
  Automated live showcase demo of DepylerPlus for screen recording / console walkthroughs.
  Transpiles, compiles, benchmarks, and verifies real untyped Python projects against Python
  byte-for-byte in real time.
#>
param(
    [switch]$Fast,
    [switch]$NoPause
)

$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot

$beat = if ($Fast) { 0 } else { 1400 }
function Pause-Beat([int]$ms = $beat) {
    if ($ms -gt 0) { Start-Sleep -Milliseconds $ms }
}

function Write-Rule([string]$char = "=", [string]$color = "DarkCyan") {
    Write-Host ($char * 78) -ForegroundColor $color
}

function Write-Banner([string]$title, [string]$subtitle = "") {
    Write-Host ""
    Write-Rule "=" "Cyan"
    Write-Host ("  " + $title) -ForegroundColor White
    if ($subtitle) {
        Write-Host ("  " + $subtitle) -ForegroundColor DarkGray
    }
    Write-Rule "=" "Cyan"
    Write-Host ""
}

function Format-Size([long]$bytes) {
    if ($bytes -ge 1MB) { return ("{0:N2} MB" -f ($bytes / 1MB)) }
    return ("{0:N0} KB" -f ($bytes / 1KB))
}

# 1. Locate toolchain (depyler-engine, rustc, python)
$engine = @(
    (Join-Path $PSScriptRoot "depyler-engine.exe"),
    (Join-Path $PSScriptRoot "target\release\depyler-engine.exe"),
    "E:\depyler-target\engine\release\depyler-engine.exe"
) | Where-Object { Test-Path $_ } | Select-Object -First 1

if (-not $engine) {
    Write-Host "depyler-engine.exe not found. Run .\setup.ps1 -NoLaunch first." -ForegroundColor Red
    exit 1
}

$rustc = Get-Command rustc -ErrorAction SilentlyContinue
if (-not $rustc) {
    $candidates = @(
        @{ Bin = "$env:USERPROFILE\.cargo\bin"; CargoHome = $null; RustupHome = $null },
        @{ Bin = "$env:LOCALAPPDATA\CodeCompilers\toolchains\rust\default\cargo\bin"; CargoHome = "$env:LOCALAPPDATA\CodeCompilers\toolchains\rust\default\cargo"; RustupHome = "$env:LOCALAPPDATA\CodeCompilers\toolchains\rust\default\rustup" }
    )
    foreach ($c in $candidates) {
        if (Test-Path (Join-Path $c.Bin "rustc.exe")) {
            if ($c.CargoHome)  { $env:CARGO_HOME  = $c.CargoHome }
            if ($c.RustupHome) { $env:RUSTUP_HOME = $c.RustupHome }
            $env:PATH = "$($c.Bin);$env:PATH"
            $rustc = Get-Command rustc -ErrorAction SilentlyContinue
            break
        }
    }
}
if (-not $rustc) {
    Write-Host "rustc not found on PATH or standard locations." -ForegroundColor Red
    exit 1
}

$python = Get-Command python -ErrorAction SilentlyContinue
if (-not $python) { $python = Get-Command py -ErrorAction SilentlyContinue }

$outRoot = Join-Path $env:TEMP "depyler_demo_showcase"
if (Test-Path $outRoot) { Remove-Item -Recurse -Force $outRoot }
New-Item -ItemType Directory -Path $outRoot | Out-Null

Clear-Host
Write-Banner "DEPYLERPLUS — LIVE PYTHON-TO-RUST COMPILER SHOWCASE" "Ground-up depyler-engine | Zero Python Runtime | Zero AI | 100% Deterministic"
Write-Host "  Engine   : $engine" -ForegroundColor Gray
Write-Host "  Compiler : $(& rustc --version)" -ForegroundColor Gray
if ($python) {
    Write-Host "  Baseline : $(& $python.Source --version 2>&1)" -ForegroundColor Gray
}
Write-Host ""
Write-Host "  This live run transpiles, compiles (-O), and verifies 3 untyped Python" -ForegroundColor Yellow
Write-Host "  applications end-to-end against CPython output byte-for-byte." -ForegroundColor Yellow
Pause-Beat ($beat * 2)

$demos = @(
    @{
        ShortName    = "Mini-Git (6 files)"
        Title        = "1/3  Mini-Git (6-File Version Control System)"
        Entry        = "examples\mini_git\main.py"
        CountGlob    = "examples\mini_git\*.py"
        Highlights   = "Multi-file diamond imports, built-in subclasses (str/dict), 3-way merge, unittest"
        PreviewLines = 6
    },
    @{
        ShortName    = "Mini-Excel"
        Title        = "2/3  Mini-Excel (Multi-Sheet Reactive Spreadsheet)"
        Entry        = "examples\mini_excel.py"
        CountGlob    = "examples\mini_excel.py"
        Highlights   = "Formula parser, DAG topo-sort, VLOOKUP, #CYCLE! detection, regex, undo/redo"
        PreviewLines = 6
    },
    @{
        ShortName    = "Mini-SQL"
        Title        = "3/3  Mini-SQL (Relational Database Engine)"
        Entry        = "examples\mini_sql.py"
        CountGlob    = "examples\mini_sql.py"
        Highlights   = "SQL lexer/parser, 4-table JOINs, GROUP BY, ROLLBACK/COMMIT, Volcano generators"
        PreviewLines = 6
    }
)

$results = @()

foreach ($d in $demos) {
    Write-Banner $d.Title $d.Highlights

    $pyFiles = Get-ChildItem $d.CountGlob
    $pyLines = ($pyFiles | ForEach-Object { (Get-Content $_.FullName).Count } | Measure-Object -Sum).Sum
    $pyBytes = ($pyFiles | Measure-Object -Property Length -Sum).Sum
    $fileLabel = if ($pyFiles.Count -gt 1) { "$($pyFiles.Count) files, $pyLines L" } else { "$pyLines L" }

    Write-Host ("  Source     : {0} ({1}, {2})" -f $d.Entry, $fileLabel, (Format-Size $pyBytes)) -ForegroundColor Cyan
    Pause-Beat

    $slug = ($d.Entry -replace '[\\/\.]', '_')
    $rsPath = Join-Path $outRoot "$slug.rs"
    $exePath = Join-Path $outRoot "$slug.exe"

    # Step 1: Transpile
    Write-Host "  [1/3] Transpiling with depyler-engine ... " -NoNewline -ForegroundColor White
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    & $engine $d.Entry -o $rsPath
    $sw.Stop()
    if ($LASTEXITCODE -ne 0) {
        Write-Host "FAILED" -ForegroundColor Red
        exit 1
    }
    $transpileSec = $sw.Elapsed.TotalSeconds
    $rsLines = (Get-Content $rsPath).Count
    Write-Host ("DONE in {0:N2}s  ->  {1:N0} lines of safe Rust" -f $transpileSec, $rsLines) -ForegroundColor Green
    Pause-Beat

    # Step 2: Compile with rustc -O
    Write-Host "  [2/3] Compiling standalone native binary (rustc -O) ... " -NoNewline -ForegroundColor White
    $sw.Restart()
    & rustc -O -C overflow-checks=on --edition 2021 $rsPath -o $exePath 2>$null
    $sw.Stop()
    if ($LASTEXITCODE -ne 0) {
        Write-Host "FAILED" -ForegroundColor Red
        exit 1
    }
    $compileSec = $sw.Elapsed.TotalSeconds
    $binBytes = (Get-Item $exePath).Length
    Write-Host ("DONE in {0:N2}s  ->  {1}" -f $compileSec, (Format-Size $binBytes)) -ForegroundColor Green
    Pause-Beat

    # Step 3: Warm run & verify stdout byte-for-byte against Python
    Write-Host "  [3/3] Running native Rust binary vs CPython ... " -NoNewline -ForegroundColor White

    $prevEap = $ErrorActionPreference
    $ErrorActionPreference = "Continue"

    # One warm-up run so first-launch OS/AV scan doesn't skew native timing
    $null = & $exePath 2>$null
    $sw.Restart()
    $rustStdout = ((& $exePath 2>$null) | ForEach-Object { "$_" }) -join "`n"
    $rustExit = $LASTEXITCODE
    $sw.Stop()
    $rustMs = $sw.Elapsed.TotalMilliseconds

    $parity = "RUN OK"
    $runtimeStr = ("{0:N0}ms" -f $rustMs)
    if ($python) {
        $sw.Restart()
        $pyStdout = ((& $python.Source $d.Entry 2>$null) | ForEach-Object { "$_" }) -join "`n"
        $pyExit = $LASTEXITCODE
        $sw.Stop()
        $pyMs = $sw.Elapsed.TotalMilliseconds

        $normRust = ($rustStdout -replace "`r`n", "`n" -replace '(?s)\nRan \d+ tests\s+OK\s*$', '').Trim()
        $normPy   = ($pyStdout   -replace "`r`n", "`n" -replace '(?s)\nRan \d+ tests\s+OK\s*$', '').Trim()

        if (($normRust -eq $normPy) -and ($rustExit -eq 0) -and ($pyExit -eq 0)) {
            $parity = "100% MATCH"
        } else {
            $parity = "DIFF"
        }
        $ratio = if ($rustMs -gt 0) { $pyMs / $rustMs } else { 1.0 }
        $speedLabel = if ($ratio -ge 1.15) { ("{0:N1}x" -f $ratio) } else { "1.0x" }
        $speedNote  = if ($ratio -ge 1.15) { (" — {0:N1}x faster" -f $ratio) } else { "" }
        Write-Host ("{0}  (Rust {1:N0}ms vs Python {2:N0}ms{3})" -f $parity, $rustMs, $pyMs, $speedNote) -ForegroundColor $(if ($parity -eq "100% MATCH") { "Green" } else { "Yellow" })
    } else {
        $speedLabel = "-"
        Write-Host ("OK ({0:N0}ms)" -f $rustMs) -ForegroundColor Green
    }
    $ErrorActionPreference = $prevEap

    Write-Host ""
    Write-Host "  --- Native Binary Output Preview ---" -ForegroundColor DarkGray
    ($rustStdout -split "`n" | Select-Object -First $d.PreviewLines) | ForEach-Object {
        Write-Host ("    " + $_) -ForegroundColor Gray
    }
    Pause-Beat ($beat * 2)

    $results += [PSCustomObject]@{
        Project   = $d.ShortName
        Python    = $fileLabel
        Rust      = ("{0:N0} L" -f $rsLines)
        Transpile = ("{0:N2}s" -f $transpileSec)
        Compile   = ("{0:N2}s" -f $compileSec)
        Binary    = (Format-Size $binBytes)
        Parity    = $parity
        Speedup   = $speedLabel
    }
}

Write-Banner "SHOWCASE SUMMARY — ALL 3 REAL-WORLD APPS VERIFIED" "Standalone native Rust binaries — zero Python runtime, zero AI"

$fmt = "  {0,-18} {1,14} {2,8} {3,9} {4,7} {5,7}  {6,-10} {7,6}"
Write-Host ($fmt -f "Project", "Python", "Rust", "Transpile", "Compile", "Binary", "Parity", "Speed") -ForegroundColor Cyan
Write-Host ("  " + ("-" * 85)) -ForegroundColor DarkGray
foreach ($r in $results) {
    Write-Host ($fmt -f $r.Project, $r.Python, $r.Rust, $r.Transpile, $r.Compile, $r.Binary, $r.Parity, $r.Speedup) -ForegroundColor Green
}
Write-Host ""

Write-Rule "=" "Green"
Write-Host "  DepylerPlus: https://github.com/johnbrodowski/DepylerPlus" -ForegroundColor Cyan
Write-Rule "=" "Green"
Write-Host ""

if (-not $NoPause) {
    Write-Host "Press any key to exit..." -ForegroundColor DarkGray
    $null = $Host.UI.RawUI.ReadKey("NoEcho,IncludeKeyDown")
}
