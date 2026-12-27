# DEPYLER-ENGINE-BYTES review: defects found after bytes and library functions

A review compared converted programs with Python 3.12 after the `bytes` type and
more library functions were added (DEPYLER-ENGINE-BYTES, DEPYLER-ENGINE-STDLIB1).
The contract is `.pmat-work/DEPYLER-ENGINE-BYTES-REVIEW/contract.json`; the cases
are in `tests/programs/p24_bytes.py`, `tests/programs/p25_plain_library.py` and
`tests/programs.rs`.

"Refused" means the converter rejects the program. "Stops" means the converted
program ends with "The converted program does not support ..." (exit 101), used
where only the running program can tell.

## The listed defects

| # | Defect | What was done |
|---|--------|---------------|
| 1 | `str` methods on values of unknown type dropped arguments; `partition` missing | Fixed. All arguments are followed; too many is `TypeError`; a method the support code lacks stops. The same holds for list, tuple and dict methods. |
| 2 | `open(.., "rb").read()` returned `str` | Fixed. A mode written with `b` gives a file of bytes, also through a variable of unknown type. A mode with `+` or `b` that is not written out is refused or stops. Encodings other than utf-8 are refused. |
| 3 | Octal escapes never matched; `(?i)` and `(?m)` failed at run time | Fixed: octal escapes, `\a`, `\U`, leading `(?imsau)`. Lookbehind, atomic groups, possessive repeats, conditional groups, `(?P=name)`, verbose mode and scoped flags are refused (literal pattern) or stop. |
| 4 | Comparison methods not found on values of unknown type | Fixed, including `functools.total_ordering` and reflected methods. |
| 5 | A function left through `contextlib.suppress` raised instead of returning `None` | Fixed: the annotated return type also allows `None`. The same for `except` blocks that only pass. |
| 6 | Patterns of `str` and `bytes` mixed | Fixed for compiled patterns in a list and for `re.split` and `re.findall` with both arguments untyped. |
| 7 | `int()` with a bad base or base 0 panicked | Fixed. A number past 64 bits raises `OverflowError`; digits outside ASCII stop. |
| 8 | Unknown codec ended the program | Fixed: `LookupError`. A codec or error handler Python has and the converter lacks stops (refused when written out). |
| 9 | `bisect.insort` never tried the reflected method | Fixed with 4. |
| 10 | `repr` printed unprintable characters raw | Fixed with a table taken from Python 3.12. |
| 11 | `sep.join([] if c else [1])` did not build | Fixed. Where Python raises `TypeError` for the items, the converter refuses. |
| 12 | `Iterator[bytes]` override of a method returning `Iterator[Any]` refused | Fixed: the iterator is converted as it is read. |
| 13 | Bare `raise` in a function called from `except` refused | Fixed; `RuntimeError` when nothing is being handled. Still refused when written inside `finally`. |
| 14 | `str % bytes`, `str % tuple` refused | Fixed. `bytes % ...` stays refused. |
| 15 | `functools.partial` | Partly fixed: calls with different argument types now work. See below. |

## Found while reproducing, and fixed or refused

- `re.split` `maxsplit` and `re.sub` `count=` were dropped, as were `maxsplit` on
  compiled patterns. Replacement templates now follow Python's escape rules.
- `list.index` and `tuple.index` ignored `start`; `str.count`, `str.index` and
  `str.startswith` ignored bounds; `splitlines` and `expandtabs` ignored their
  argument and `splitlines` knew only `\n` and `\r`.
- Extra or unknown arguments to methods of built-in values are refused.
- Methods of an object of unknown type now check the argument count; keyword
  arguments to them stop. `list.sort(reverse=True)` on such a value was ignored.
- A match object printed with the default object `repr`.

## Left unfixed

- `functools.partial` over a function with a default cannot be called both with
  and without the optional argument: refused ("calling a function value with
  these arguments").
- A class taken from a list and called (`for cls in [A, B]: cls()`) is refused.
- `for` over a user class with `__iter__`, when its type is only known at run
  time, raises `TypeError`. Older than these changes.
- `argparse.add_argument` ignores `nargs`, `required` and `choices`. Older than
  these changes and not covered here.
