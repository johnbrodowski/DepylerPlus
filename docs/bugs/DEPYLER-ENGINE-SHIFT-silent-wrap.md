# DEPYLER-ENGINE-SHIFT: shifts and conversions could give a wrong whole number

**Severity:** P0 (converted program gave wrong output without any error)
**Found:** 2026-12-26, benchmarking `sunfish.py`
**Contract:** `.pmat-work/DEPYLER-ENGINE-SHIFT/contract.json`

## Symptom

`1 << 63` became `-9223372036854775808` in the converted program. Sunfish uses it as
its "no time limit" value, so the search stopped after depth 1.

## Root cause

The engine emitted Rust's `<<` for Python's `<<`. Overflow checks cover a shift
*count* of 64 or more, not bits shifted out of the value. This broke the engine's own
rule that a whole number beyond 64 bits stops the program.

Two related gaps in the same area:

- `>>` by 64 or more stopped the program, where Python gives 0 or -1.
- `int()` of a float between 2^63 and 9.3e18 silently returned the wrong number.

## Fix

| Where | Change |
|-------|--------|
| `gen/expr.rs` `arithmetic` | `<<` goes through `py::shift_left`; `>>` through `py::shift_right` unless the count is written and below 64 |
| `gen/expr.rs` `written_number` | a calculation in written numbers holding a shift is worked out exactly while converting, if it fits |
| `gen/expr.rs` `stored` | a constant beyond 64 bits stored straight into a decimal keeps its exact value; anywhere else it stops |
| `gen/convert.rs` `coerce` | a negative constant turned into a decimal keeps brackets, so a power applies to the whole number |
| `gen/expr.rs` `masked_shift` | `(a << b) & mask` keeps working for hashes, where the lost bits are masked off |
| `gen/expr.rs` `grouped` | `(a \| b) & c` and the like keep their brackets (an older silent error) |
| `gen/stmt.rs` | `a, b = 1.5, 1 << 63` passes the decimal hint to each item |
| `runtime/core.rs` | `shift_left`, `shift_right`, shifts on any-type values, `int_from_float` range |

## What is still limited

Whole numbers are 64-bit. A program that really needs a bigger one as a whole number
now stops with `OverflowError` instead of printing a wrong answer.

## Tests

`crates/depyler-engine/tests/programs.rs`: `p23_big_shifts` and
`a_number_beyond_64_bits_stops_the_program`.

## Found in review, older than this change and NOT fixed

Each of these was reproduced on 2026-12-26. Some differ from Python silently, others stop or fail to build.

- `a / b` and int compared with float are wrong above 2^53
- `round(n, -2)` on a whole number ignores the `-2`
- `round`, `math.floor`, `ceil`, `trunc` on an any-typed large whole number lose precision
- float `**` overflow and `0.0 ** -1` print `inf` instead of raising
- float `//` and `divmod` differ for infinite divisors and very large quotients
- `sum()` of an any-typed list of floats skips Python's error compensation
- the smallest 64-bit number `// -1` reports division by zero
- `int("99999999999999999999")` raises `ValueError`
- a program's `except OverflowError` or `except Exception` also catches the "too large" stop
- `json.loads` of a number beyond 64 bits fails to parse
- `print(5000000000)`: a plain written number above 32 bits can fail to build
- `ledger` (harness sample app) no longer builds (`py::cast` on `&()`), from a commit after `a9d7a60e`
