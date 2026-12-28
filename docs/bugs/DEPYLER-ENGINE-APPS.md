# DEPYLER-ENGINE-APPS: making real programs convert, one at a time

Contract: `.pmat-work/DEPYLER-ENGINE-APPS/contract.json`.
Test: `crates/depyler-engine/tests/programs/p54_report_script_shapes.py`.

## Program 1: a JSON document validator (standard library only)

It converted, and the Rust had 24 compile errors, from four causes.

| Cause | Root | Fix |
|---|---|---|
| `def f(x, required=REQUIRED)` named a module value that was not in scope at the call | A name as a default was written out again at each call | A default that names a module variable is now kept from where the function is defined, as Python does (`call.rs`, `plain_default`). Module-level functions and class methods only |
| A value checked for `None` was then treated as always `None`, and the method called on it was dropped | A type "none or unknown" survived into the last pass, and the unknown part made the call disappear | `narrow.rs`, `narrowed`: "none or anything" is read as anything |
| `%` with nine values | Tuples were supported up to eight | Up to twelve in `runtime/core.rs`; a longer `%` argument list is written as a list of values |
| `dict(mapping, name=value)` | The added key was always a plain string | It is converted to the dictionary's key type (`builtins.rs`) |

The first fix also corrects an older silent difference: a default naming a
module variable that was rebound later used the new value.

A first fix for the second cause, in `Types::see`, was far too broad: it broke
four test programs and the `sunfish` build. It was withdrawn.

Running its self-test beside Python's then showed a fifth fault: it built, and
stopped at run time on `update(name=value)` called on a dictionary whose type is
only known while running. Fixed in `runtime/core.rs` (`call_kw`), with `update()`
given nothing. With that, the self-test prints what Python prints. Reading a
document from a file, and the summary line after it, were not run.

## Program 2: a profiling-log summary (`sys` and `collections` only)

Test: `crates/depyler-engine/tests/programs/p55_report_tables.py`. It was
refused at one place after another; each was fixed in turn.

| Refused or wrong | Fix |
|---|---|
| `open(path, errors="replace")` | `replace` and `ignore` for reading text (`builtins.rs`, `files.rs`) |
| `dict(w.split("=", 1) for w in words)` | Items that are lists must hold two each (`builtins.rs`, `entries`) |
| `collections.defaultdict` was not supported | A dictionary now carries what to make for a missing key (`core.rs`, `Dict::at`), so it stays a defaultdict wherever it is passed |
| `print(a, a.pop())` showed `a` before the `pop` | Arguments are worked out first when a later one could change an earlier one (`builtins.rs`, `print`). Older fault, found by the test |
| `__doc__` as a value | The text at the top of the program (`expr.rs`) |

A review with small programs then found faults in these, all fixed and in the
same test: `isinstance(d, defaultdict)` was false, `type(d).__name__` said
`dict`, `dict | defaultdict` lost the factory, `defaultdict()` and
`defaultdict(deque)` printed wrongly, `__doc__` in a class body gave the
module's text (now refused), and `dict()` refused a list of two-item lists or
failed on one read from JSON. Three were older: `print` still showed stale
values from inside lists and f-strings, and `dict | dict` and
`dict(x, k=d[...])` lost data when a variable was named `d`.

Text encoding: a converted program always reads text as UTF-8. Python 3.12 on
Windows assumes the system's code page when `open()` names no encoding, so the
two differ there on text that is not ASCII, unless Python runs in UTF-8 mode.

## Program 3: a benchmark table writer (`json`, `sys`, `collections`)

Test: `crates/depyler-engine/tests/programs/p56_stored_methods.py`.

It was refused at `write = out.append`: a container's method kept under another
name. `list.append`, `set.add` and `dict.get` can now be kept and called later,
and hold the object they were taken from, as in Python (`expr.rs`,
`bound_method`).

## Program 4: a camera table writer (`argparse`, `struct`, `sys`)

Test: `crates/depyler-engine/tests/programs/p57_binary_tables.py`.

It was refused at `struct.iter_unpack`, then at `bytearray`. Both are added:

- `struct.iter_unpack`, and `struct` formats with a count filled in at run time
  (`"<%dQ" % n`) when every field is of one kind.
- `bytearray`: made from bytes or a count; `+=`, `append`, `extend`, one item
  read or written, a slice assigned, `len`, `bytes()`, comparing and printing.
  One put where bytes or other values also go is refused, so that it never
  behaves differently without saying so.

Comparing wrong command lines then showed that the existing `argparse` support
ignored `required`, `choices`, `help` and options it did not know, so converted
programs carried on where Python stops with a message. Tests:
`p58_command_lines.py` and `p59_argument_values.py`.

- `argparse` was rewritten to follow CPython 3.12: matching, abbreviations,
  errors, exit codes, usage and help text.
- `type=Path` gives a real path object, which keeps its methods although its
  type is not followed.

## Found by reviewing programs 3 and 4

Fixed: a stored `dict.get` that did not build; an `Optional` `bytearray` that
never equalled `bytes`; `parse_args(argv)` failing when `argv` is None; named
arguments to path methods; `str / path`; `with path.open()`; `enumerate` with a
start that can fail; `os.path.exists("")` giving True; `vars(args)`; `type=`
given a lambda or raising `ArgumentTypeError`.

Still wrong, and in general conversion rather than in these changes:

- `print(range(3))` shows a tuple.
- `float("1__0")` is accepted.
- A nested field in `str.format`, as in `"{:{}}"`, raises an error.
- `a / b if b else 0` prints `0.0` where Python prints `0`.
- A value of unknown type passed to a `float` parameter prints as `2.0`, and
  None passed to a `str` parameter raises `TypeError`.

## Not fixed

- A function inside a function whose default names a module variable is as it
  was: it can fail to build.
- `update(name=value)` on a dictionary with a known type is refused.
- `defaultdict` with entries to start from, as in `defaultdict(int, d)`, is refused.
- `errors=` on `Path.read_text` is refused when the path's type is known.
- `argparse`: subcommands, argument groups, mutually exclusive groups,
  `parse_known_args`, `set_defaults` and assigning to `args.x` are refused.
  Help is wrapped to 80 columns unless `COLUMNS` says otherwise.
- On an argument value, `sort(key=...)`, numeric methods such as
  `is_integer`, and less common path methods such as `glob` stop the program
  with a message.
- Reading a slice of a `bytearray` is refused.
- An unsigned 64-bit field of 2^63 or more stops the program with an error.
- A stored `dict.get` called with a fallback value is refused, as are other
  container methods kept under a name.
- A tuple of more than twelve values, other than as a `%` argument, does not build.
