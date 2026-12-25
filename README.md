<div align="center">
  <img src="docs/hero.svg" alt="depyler" width="800">

  # DepylerPlus

  **A Python-to-Rust transpiler for both untyped and typed Python applications — with semantic verification, Python object semantics, and stand-in Rust library support.**

  [![License](https://img.shields.io/badge/License-MIT-blue.svg)](https://opensource.org/licenses/MIT)
</div>

---

DepylerPlus extends Depyler with a second conversion engine (`crates/depyler-engine`) that compiles **untyped** Python applications directly into standalone, compiling Rust — preserving shared mutable objects, class hierarchies, exceptions, generators, closures, and dynamic values — while falling back to the original type-directed engine (`crates/depyler-core`) for library-only modules or specialized constructs.

## Table of Contents

- [What's New in DepylerPlus](#whats-new-in-depylerplus)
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

## Verified Test Results

### Core & Engine Test Suites

| Suite | Result | Notes |
|-------|--------|-------|
| **`depyler-engine` end-to-end tests** | **25 / 25 passed (100%)** | Transpiles, compiles with `rustc`, and matches Python stdout & exit code |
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

## Features

- **Untyped & Typed Python Transpilation** — Works on unannotated Python apps via `depyler-engine` as well as annotated code via `depyler-core`
- **Python Object & Exception Semantics** — Shared mutable containers, inheritance, `super()`, `isinstance()`, generators, closures, and custom exception classes
- **Stand-In Library Layer** — Map external Python packages (e.g. `pygame`) to native Rust crates via type stubs
- **Memory Safety Analysis** — Infers ownership and borrowing patterns automatically
- **Semantic Verification** — Property-based and end-to-end testing to verify behavioral equivalence
- **Single-Command Compilation** — Compile Python to native binaries with `depyler compile`
- **27+ Stdlib Modules** — Support for common Python standard library modules (`json`, `heapq`, `math`, `re`, `string`, `csv`, `os`, `pathlib`, `collections`, and more)

## Installation

```bash
cargo install depyler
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
