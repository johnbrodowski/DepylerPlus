<div align="center">
  <img src="docs/hero.svg" alt="depyler" width="800">

  # DepylerPlus

  **Built on a brand-new, ground-up Python-to-Rust conversion engine (`depyler-engine`) — compiling real, untyped, multi-file Python applications into standalone native Rust binaries with zero Python runtime and zero AI.**

  [![License](https://img.shields.io/badge/License-MIT-blue.svg)](https://opensource.org/licenses/MIT)
</div>

---

> [!IMPORTANT]
> **Not a minor fork of Depyler — a completely new engine.**
> DepylerPlus replaces the core compilation strategy with a **ground-up new conversion engine (`crates/depyler-engine`)** that works fundamentally differently from upstream Depyler (`depyler-core`). Every application benchmark below runs **100% through the new `depyler-engine`** with zero fallback to the legacy engine. The original `depyler-core` is retained only as an optional fallback for standalone, non-executable library modules.

### How the Rebuilt Engine Differs from Upstream Depyler

| Area | Upstream Depyler (`depyler-core`) | DepylerPlus New Engine (`depyler-engine`) |
|------|-----------------------------------|-------------------------------------------|
| **Type annotations** | Type-directed; expects annotated functions and small typed scripts | **Whole-program type inference on 100% untyped Python**, falling back to checked `py::Value` only where a single static type cannot be proven |
| **Program scope** | Primarily single-file functions / typed scripts | **Full multi-file applications** with local import bundling, diamond deduplication, classes, and `unittest` suites |
| **Python runtime semantics** | Value-oriented translation; limited dynamic object/exception fidelity | **True Python semantics in safe Rust**: shared mutable lists/dicts/objects, multi-level inheritance, `super()`, `isinstance()`, built-in subclassing (`str`/`dict`/`list`/`int`), `try`/`except`/`finally` unwinding, `yield` generators, closures, decorators, and `**kwargs` |
| **Third-party libraries** | Hardcoded mappings inside the compiler source | **Drop-in `DEPYLER_LAYERS` plugin crates** — self-describing Rust wrappers parsed automatically with `syn`, zero compiler rebuilds |
| **Real-world verification** | Unit/snippet tests | **Standalone `rustc -O` native binaries** verified byte-for-byte against Python on real GitHub apps (chess engine, bytecode VM, games, SQL engine, spreadsheet, 6-file VCS) |

## Table of Contents

- [What's New in DepylerPlus](#whats-new-in-depylerplus)
- [Why DepylerPlus?](#why-depylerplus)
- [Verified Test Results](#verified-test-results)
- [Features](#features)
- [Installation](#installation)
- [Quick Start](#quick-start)
- [Usage](#usage)
- [Supported Python Features](#supported-python-features)
- [Stdlib Module Support](#stdlib-module-support)
- [Architecture](#architecture)
- [Documentation](#documentation)
- [Quality Metrics](#quality-metrics)
- [Contributing](#contributing)
- [License](#license)

## What's New in DepylerPlus

- **Untyped Application Engine (`depyler-engine`)**: Infers types across functions and classes without requiring type annotations, falling back to a checked dynamic `py::Value` only where a single static type cannot be proven.
- **Python Runtime Semantics**: Preserves shared references for lists, dicts, and objects; multi-level class inheritance, `super()`, and `isinstance()`; exception propagation across calls (`try`/`except`/`finally`); `yield` generators; closures; and checked 64-bit integer arithmetic.
- **Stand-In Rust Library Layer**: Converts programs using external Python libraries (such as `pygame`) against native Rust stand-in crates guided by type stubs.
- **Recent Fixes**:
  - Built-in `string.*` module constants (`ascii_lowercase`, `digits`, `hexdigits`, etc.) now resolve before unmapped third-party module paths (fixing all 24 `string.*` constant tests).
  - Dynamic `abs()` support on `py::Value` (with overflow and type checks) and `bool`.
  - Ternary expression (`a if cond else b`) type inference no longer forces branches into an incompatible narrower type from an earlier pass.
  - Added `str.format()` (positional, numbered, keyword, `!s`/`!r`, format specs), `collections.namedtuple` (assignment, subclassing, defaults, and unpacking), `itertools.count`, tuple repetition (`tuple * int`), 64-bit bitshifts, and dynamic `str` methods on `py::Value`.
  - Added **multi-file local Python project bundling** (`import mod`, `from mod import ...`, relative imports, diamond deduplication, `__main__` guard stripping), **built-in subclassing** (`str`, `dict`, `list`, `int` with inner delegation, slicing & `isinstance`), **`unittest.TestCase`** (`assertEqual`/`assertRaises`/`unittest.main`), `collections.ChainMap`, `type()`, and `tempfile.gettempdir`.
  - Added **`argparse.ArgumentParser`** (`add_argument`, `parse_args`, `Namespace`), **dynamic `py::Value` kwargs/`*args` dispatch (`py::call_kw`)**, and **custom function & method decorators**.

## Why DepylerPlus?

### Plugin-Style Stand-In Library Layer (`DEPYLER_LAYERS`)

Most Python-to-native tools either bundle CPython or hardcode a small list of stdlib mappings inside the compiler. **DepylerPlus takes a different approach:** nothing about third-party libraries is hardcoded in `depyler-engine`.

Instead, you drop a thin Rust wrapper crate for any external Python package into a `DEPYLER_LAYERS` folder (e.g., `libraries/pygame/src/lib.rs`, `libraries/requests/src/lib.rs`) annotated with one-line doc comments:

```rust
/// python: rect(surface, color, rect, width=0)
pub fn draw_rect(surface: &mut Surface, color: Color, rect: Rect, width: i32) { ... }

/// python: iter(x, y)
pub struct Vec2 { pub x: f64, pub y: f64 }
```

When a Python script does `import <package>`, `depyler-engine` parses `libraries/<package>/src/lib.rs` with `syn`, automatically learns every Python name, parameter default, borrow, and type cast, emits native Rust calls, and wires the dependency into `Cargo.toml` — **no compiler edits or rebuilds required**. Build a bridge once (by hand or with an offline model), and every future Python app using that library compiles to standalone native Rust deterministically in milliseconds.

### How DepylerPlus Compares

| Approach | Standalone Rust Binary | Untyped Multi-File Python | Third-Party Libraries | Deterministic (No AI at Transpile Time) |
|----------|------------------------|---------------------------|-----------------------|-----------------------------------------|
| **DepylerPlus (`depyler-engine`)** | **Yes** (zero Python runtime) | **Yes** (shared objects, inheritance, exceptions, `yield`, built-in subclasses) | **Drop-in `DEPYLER_LAYERS` Rust wrapper crates** (build once, reuse forever) | **Yes** (~0.03s–0.16s per app) |
| **Nuitka / Cython** | No (bundles/links CPython) | Yes | Runs original Python packages via CPython runtime | Yes |
| **Codon** | Native (LLVM), not Rust | Limited (typed/static subset) | Calls back into `libpython` (`from python import`) | Yes |
| **`py2many` / upstream `depyler`** | Yes | Limited (type-annotated code) | Hardcoded inside compiler source (requires compiler rebuild) | Yes |
| **Pure LLM Converters** | Varies | Varies | Re-invents mappings every run (token cost & hallucination risk) | No |

## Verified Test Results

### Core & Engine Test Suites

| Suite | Result | Notes |
|-------|--------|-------|
| **`depyler-engine` end-to-end tests** | **27 / 27 passed (100%)** | Transpiles, compiles with `rustc`, and matches Python stdout & exit code |
| **`depyler-core` unit test suite** | **23,412 / 23,420 executed passed (99.97%)** | 23,436 total (16 ignored; with `rustfmt` on PATH). Remaining 8 are 3 `cargo_first` environment checks + 5 pre-existing/format assertions |

### GitHub & Stress-Test Benchmarks

All benchmarks were freshly transpiled with `depyler-engine` and compiled with `rustc -O -C overflow-checks=on --edition 2021` into standalone native Windows binaries (zero Python runtime required):

| Project / Source | Python Input | Generated Rust | Transpile | Compile (`-O`) | Binary Size | Verification |
|------------------|-------------:|---------------:|----------:|---------------:|------------:|--------------|
| **[thomasahle/sunfish](https://github.com/thomasahle/sunfish)** (`sunfish.py`, standalone chess engine) | 641 lines (31.3 KB) | 6,255 lines (225.3 KB) | **0.12s** | 10.86s | 864 KB | Live UCI search (`e2e4 e7e5` → `bestmove d2d4`) matches Python depth-for-depth & score-for-score |
| **[iafisher/tiny-interpreter](https://github.com/iafisher/tiny-interpreter)** (`tiny.py`, 100% unmodified) | 657 lines (20.0 KB) | 7,059 lines (240.5 KB) | **0.07s** | 6.76s | 663 KB | Compiles & runs `--test` natively: **10 / 10 `unittest` tests OK** |
| **[asweigart/PythonStdioGames](https://github.com/asweigart/PythonStdioGames)** (`blackjack.py`, 100% unmodified) | 239 lines (8.1 KB) | 5,496 lines (190.6 KB) | **0.03s** | 6.26s | 506 KB | Compiles & runs interactively natively (`str.format()` + CLI loop) |
| **[examples/mini_sql.py](examples/mini_sql.py)** (Relational SQL engine, untyped) | 1,272 lines (42.3 KB) | 8,165 lines (282.7 KB) | **0.16s** | 14.01s | 1,112 KB | **Exact byte-for-byte match** vs Python (4-table joins, `GROUP BY`, `ROLLBACK`/`COMMIT`, JSON) |
| **[examples/mini_excel.py](examples/mini_excel.py)** (Multi-sheet reactive spreadsheet, untyped) | 899 lines (29.8 KB) | 7,251 lines (254.5 KB) | **0.14s** | 13.21s | 990 KB | **Exact byte-for-byte match** vs Python (`re`, `tempfile`, `VLOOKUP`, `#CYCLE!`, undo/redo) |
| **[examples/mini_git/](examples/mini_git/)** (6-file Git-like VCS, untyped) | 449 lines (14.5 KB) | 6,350 lines (222.3 KB) | **0.07s** | 7.93s | 800 KB | **Exact hashes + 2 / 2 `unittest` tests OK** (diamond imports, `Oid(str)`, `CommitMeta(dict)`, 3-way merge) |

### Compared with Codon, Nuitka and Shed Skin

Two programs were given to all four compilers: [`examples/mini_sql.py`](examples/mini_sql.py) and [`sunfish.py`](https://github.com/thomasahle/sunfish), a chess engine. Both were also used while developing DepylerPlus, so they favour it: this is not a neutral benchmark set. The build results are for the files as they are; the timings use the copies described in the footnotes. Measured on 2026-12-26 with DepylerPlus at commit `9c03d097` plus the [shift fix](docs/bugs/DEPYLER-ENGINE-SHIFT-silent-wrap.md) made that day. The `sunfish.py` row in the table above used a shorter 641-line copy, with the `sunfish_ui` import and a settings table removed; the results here start from the unchanged 662-line file.

**Does it build?**

| Program | DepylerPlus | Nuitka 4.4.4 | Codon 0.20.9 | Shed Skin 1.0 |
|---------|-------------|--------------|--------------|---------------|
| `mini_sql.py`, unchanged | ✅ Builds | ✅ Builds | ❌ Type error: a field holds both text and decimals (line 98) | ❌ No `json` module |
| `sunfish.py`, unchanged | ❌ Does not convert: the library function `sunfish_ui.uci.run` (line 592) | ⚠️ Builds, then stops at startup ¹ | ❌ Type error on a slice (line 86) | ❌ No `collections.namedtuple` |
| `sunfish.py`, benchmark copy ² | ✅ Builds | ✅ Builds | ❌ Same error | ❌ Same error |

**Does the output match Python's, byte for byte?**

| Test | DepylerPlus | Nuitka (both setups) |
|------|-------------|----------------------|
| `mini_sql.py` | ✅ Identical | ✅ Identical |
| `mini_sql.py` workload repeated 500 times | ✅ Identical | ✅ Identical |
| Chess benchmark copy ² | ❌ Stops with `OverflowError` ³ | ✅ Identical |
| Chess benchmark copy with `1 << 63` changed to `1 << 62` ³ | ✅ Identical | ✅ Identical |

**Run time** (median of 5 runs, with the fastest and slowest in brackets; lower is better):

| Test | CPython 3.14 | CPython 3.12 | DepylerPlus | Nuitka (3.14) | Nuitka (3.12) |
|------|-------------:|-------------:|------------:|--------------:|--------------:|
| `mini_sql.py` | 0.032 s (0.030–0.035) | 0.031 s (0.028–0.070) | **0.005 s** (0.004–0.005) | 0.044 s (0.043–0.062) | 0.044 s (0.039–0.072) |
| `mini_sql.py` × 500 | **1.21 s** (1.20–1.28) | 1.32 s (1.22–1.41) | 1.32 s (1.30–1.39) | 2.56 s (2.56–2.84) | 1.89 s (1.83–1.91) |
| Chess, `1 << 62` copy ³ | 12.1 s (11.8–12.7) | 12.6 s (12.1–13.7) | **6.5 s** (6.5–7.0) | 21.6 s (21.3–22.0) | 15.0 s (14.9–15.2) |

Against CPython 3.14, DepylerPlus was about 6 times faster on the single SQL run (which is mostly startup), about 1.8 times faster on the chess search (only after the one-constant change in footnote 3), and slightly slower on the repeated SQL workload.

¹ `sunfish.py` imports a separate `sunfish_ui` package, which was not installed. The Nuitka builds stop at startup with `ModuleNotFoundError`, exactly as plain Python does.

² Sunfish normally searches until its clock runs out, which cannot be timed fairly. In the benchmark copy, `main()` is replaced by a loop that searches three fixed positions to depth 6 and prints every result and node count. The engine above `main()` is unchanged.

³ Sunfish uses `1 << 63` as its "no time limit" value, which does not fit in a 64-bit number, so the DepylerPlus program stops with `OverflowError`. Before the shift fix it silently turned the value negative and printed wrong output. The `1 << 62` copy changes that one constant so that speed can be compared, and every compiler and Python got the same copy.

**How this was measured:** Ubuntu 26.04 under WSL2 on Windows, Intel Core i7-1065G7 laptop (8 threads, 5 GB for Ubuntu), whole-program wall-clock time, all setups taking turns. DepylerPlus output was built with `rustc 1.93.1 -O -C overflow-checks=on`, Codon with `codon build -release`, and Shed Skin with `shedskin build`. Nuitka was run two ways: with its default settings on Python 3.14, and on Python 3.12 with `--static-libpython=yes`, which builds the Python interpreter into the program and is faster (Nuitka cannot yet do this with Ubuntu's 3.14). Codon and Shed Skin, which failed on both programs, each also built and ran a small test program correctly. DepylerPlus programs contain no Python. Neither set of Nuitka builds is self-contained: the 3.14 ones need Python 3.14 installed, and the 3.12 ones still load the standard library from an installed Python 3.12. Nuitka's `--standalone` mode, not timed here, bundles Python with the program instead.

## Features

- **Untyped & Typed Python Transpilation** — Works on unannotated Python apps via `depyler-engine` as well as annotated code via `depyler-core`
- **Python Object & Exception Semantics** — Shared mutable containers, inheritance, `super()`, `isinstance()`, generators, closures, and custom exception classes
- **Stand-In Library Layer** — Map external Python packages (e.g. `pygame`) to native Rust crates via type stubs
- **Memory Safety Analysis** — Infers ownership and borrowing patterns automatically
- **Semantic Verification** — Property-based and end-to-end testing to verify behavioral equivalence
- **Single-Command Compilation** — Compile Python to native binaries with `depyler compile`
- **27+ Stdlib Modules** — Support for common Python standard library modules (`json`, `heapq`, `math`, `re`, `string`, `csv`, `os`, `pathlib`, `collections`, and more)

## Installation

### One-Click Setup (Easiest)

Clone the repository and run the one-click launcher — it builds the standalone `depyler-engine` binary on first run and opens an interactive prompt that asks for your Python file or project folder (drag-and-drop supported), auto-detects entry points, transpiles to Rust, and compiles a standalone native binary:

- **Windows (double-click):** Double-click **[`Launch-DepylerPlus.bat`](Launch-DepylerPlus.bat)** (or run `.\setup.ps1` in PowerShell)
- **macOS / Linux:** Run `./setup.sh`

Once built, double-clicking `depyler-engine.exe` (or running `./depyler-engine` with no arguments) opens the interactive prompt directly:

```text
============================================================
  DepylerPlus — Python to Standalone Rust Transpiler
============================================================
  Rust compiler : ready (rustc)

  Tip: Paste or drag-and-drop a Python file or project folder.
       Type 'q' to quit.

Python file or project folder> examples/mini_git
  Found 6 Python files in examples/mini_git:
     1. main.py [entry point]
     ...
  Select entry file [1]:
  Output folder [examples/mini_git/depyler_out]:
  [1/2] Transpiling examples/mini_git/main.py ...
  Done in 0.07s -> examples/mini_git/depyler_out/main.rs (6350 lines of Rust + Cargo.toml)
  [2/2] Compile to standalone native binary? [Y/n]:
  Compiled in 7.93s -> examples/mini_git/depyler_out/main.exe (800 KB)
```

### Cargo Install (CLI)

```bash
cargo build --release -p depyler-engine
```

### Requirements

- Rust 1.83.0 or later
- Python 3.8+ (for test validation)

## Quick Start

### Compile to Binary

The fastest way to use Depyler:

```bash
# Compile Python to a standalone binary
depyler compile script.py

# Run the compiled binary
./script
```

### Transpile to Rust

```bash
# Transpile a Python file to Rust
depyler transpile example.py

# Transpile with semantic verification
depyler transpile example.py --verify
```

### Example

**Input** (`fibonacci.py`):
```python
def fibonacci(n: int) -> int:
    if n <= 1:
        return n
    return fibonacci(n - 1) + fibonacci(n - 2)
```

**Output** (`fibonacci.rs`):
```rust
fn fibonacci(n: i32) -> i32 {
    if n <= 1 {
        return n;
    }
    fibonacci(n - 1) + fibonacci(n - 2)
}
```

## Usage

### Compilation Options

```bash
# Compile with custom output name
depyler compile script.py -o my_app

# Debug build (faster compilation)
depyler compile script.py --profile debug

# Release build (optimized, default)
depyler compile script.py --profile release
```

### Transpilation Options

```bash
# Show transpilation trace
depyler transpile example.py --trace

# Explain transformation decisions
depyler transpile example.py --explain

# Analyze migration complexity
depyler analyze example.py
```

### Library Usage

```rust
use depyler::{transpile_file, TranspileOptions};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let options = TranspileOptions::default()
        .with_verification(true);

    let rust_code = transpile_file("example.py", options)?;
    println!("{}", rust_code);

    Ok(())
}
```

## Supported Python Features

| Feature | Status |
|---------|--------|
| Untyped & typed functions | Supported |
| Basic types (int, float, str, bool, None) | Supported |
| Shared mutable collections (List, Dict, Tuple, Set) | Supported |
| Control flow (if, while, for, match, ternary) | Supported |
| Comprehensions (list, dict, set) | Supported |
| Generators (`yield`) & generator expressions | Supported |
| Exception hierarchies (`try`/`except`/`finally`) | Supported |
| Classes, subclasses, `super()`, `isinstance()` | Supported |
| Closures & lambdas | Supported |
| Async/await & context managers | Supported |
| Stand-in external libraries (e.g. `pygame`) | Supported |

**Not Supported:** Dynamic code execution (`eval`, `exec`), runtime reflection, multiple inheritance, monkey patching.

## Stdlib Module Support

**27 modules validated** with 151 tests passing (100% coverage).

| Category | Modules |
|----------|---------|
| Serialization | json, struct, base64, csv |
| Date/Time | datetime, calendar, time |
| Cryptography | hashlib, secrets |
| Text | textwrap, re, string |
| Math | math, decimal, fractions, statistics |
| File System | os, pathlib, io |
| Data Structures | collections, copy, memoryview, array |
| Functional | itertools, functools |
| Random | random |
| System | sys |

See [validation report](tdd-book/VALIDATION-FINAL-2025-10-26.md) for details.

## Architecture

```
Python AST ─┬─► depyler-engine (untyped/dynamic apps, shared objects, exceptions, stand-in libs) ─► Standalone Rust + Cargo.toml
            └─► depyler-core   (HIR → type inference → syn/quote fallback for modules/typed code) ─► Rust
```

| Component | Description |
|-----------|-------------|
| Parser | RustPython AST parser |
| `depyler-engine` | Whole-program type inference with Python object/exception semantics and `py::Value` fallback |
| `depyler-core` | HIR-based type-directed Rust codegen via `syn`/`quote` |
| Stand-in Libraries | Stub-driven mapping of external Python packages to native Rust crates |
| Verification | End-to-end Python-vs-Rust output checks and property-based testing |

## Documentation

- [API Documentation](https://docs.rs/depyler)
- [MCP Quickstart](docs/MCP_QUICKSTART.md)
- [Agent Mode Guide](AGENT.md)
- [Developer Prompts](docs/prompts/)
- [Changelog](CHANGELOG.md)
- [TDD Book](tdd-book/)
- 🤖 [Coursera Hugging Face AI Development Specialization](https://www.coursera.org/specializations/hugging-face-ai-development) - Build Production AI systems with Hugging Face in Pure Rust

## Quality Metrics

| Metric | Value |
|--------|-------|
| **`depyler-engine` End-to-End Tests** | **25 / 25 passing (100%)** |
| **`depyler-core` Unit Tests** | **23,412 / 23,420 executed passing (99.97%)** |
| **Total Unit + Engine Tests** | **23,461** |
| **Untyped App Verification** | `examples/mini_sql.py` (807 lines) — exact byte-for-byte match vs Python |

Run coverage locally:
```bash
cargo llvm-cov nextest --workspace --lib --summary-only
```

## Contributing

Contributions welcome! Please follow the quality standards:

1. Write tests first (TDD)
2. Maintain 80%+ coverage for new code
3. Pass all clippy checks: `cargo clippy -- -D warnings`
4. Format code: `cargo fmt`

See [CONTRIBUTING.md](CONTRIBUTING.md) for details.


## MSRV

Minimum Supported Rust Version: **1.83**

## Cookbook

See [depyler-cookbook](https://github.com/paiml/depyler-cookbook) for examples and recipes.

## License

Licensed under MIT License. See [LICENSE](LICENSE) for details.
