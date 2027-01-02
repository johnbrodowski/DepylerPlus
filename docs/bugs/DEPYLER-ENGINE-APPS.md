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

## Program 5: a tool that shortens a binary model file (`argparse`, `os`, `struct`)

Refused at `f.tell()`. Tests: `p60_file_positions.py` and
`p61_worked_out_formats.py`.

- A file opened with `"rb"` was read whole when it was opened. It is now read
  as it is asked for, so a file larger than memory works, and `tell`, `seek`
  and `fileno` are there. In a file of text only `seek(0)` is.
- `os.stat`, `os.fstat`, `os.link`, `os.path.getsize`, `os.path.getmtime` and
  `Path.stat` were added, with `st_size` and `st_mtime` of their result, and
  `os.name`, `sys.platform` and `os.SEEK_*`.
- `struct` takes a format that is only known while running, such as
  `"<" + kind`. What it unpacks then has no static type.
- A `bytearray` is accepted where a call takes bytes-like data.
- On Windows a failed `os` or `pathlib` call said `[Errno 2] No such file or
  directory`, which is what `open` says. It now says `[WinError 2] The system
  cannot find the file specified`, with `winerror` and both file names.

## Found by reviewing program 5

Three reviewers compared small programs of the same kind with Python. Fixed,
with `p62_files_in_steps.py` and `p63_data_pieces.py` as tests:

- `for line in file` read the whole file first, so `tell()` and a later
  `read()` inside or after the loop were wrong. Each line is now read when it
  is asked for, and `next(file)` works.
- `pickle.load` read past its value, so a second one in the file was lost.
- `json.load` of a file opened with `"rb"` works.
- On Windows an open file could be deleted. It is now refused, as in Python.
- `open()` errors carry C's number and words, and `IOError` and
  `EnvironmentError` work in `isinstance`.
- `os.listdir` and `iterdir` sorted the names. They now keep the system's order.
- `os.makedirs("a/.")` works, and the size of a folder is what Python gives.
- Numbers from `fileno` mean the same file in every thread.
- Added: `"r+b"`, `"w+b"` and `"a+b"`, `name`, `mode` and `closed` of a file,
  `os.mkdir`, `os.rmdir`, `os.rename`, `os.replace`, `Path.read_bytes`,
  `Path.write_bytes`, `iter(function, last)`, and `struct` codes `e`, `p` and `P`.
- `sys.platform.startswith(...)`, `~x` on a value with no static type, a class
  constant made from an earlier one, and `+=` on an attribute that may be None
  and holds a `bytearray`.
- A `bytearray` in `find`, `count`, `in`, `startswith`, `join`, `writelines`,
  `struct.pack` and `str(data, "utf-8")`.
- Messages for a closed file and for `a, b, *c = short`.

Two more reviewers compared those fixes with Python. Fixed, with
`p64_one_step_at_a_time.py` and `p65_operators_found_late.py` as tests:

- A loop over an object whose `__iter__` is a generator ran the generator to its
  end first, so an endless one hung. `a, b = generator` did the same.
- A file of text was read whole by `open()`. It is now read a piece at a time,
  so lines added later are seen, and bad data raises where Python raises it.
- `sys.stdin` can be looped over and read.
- A mode only known while running is checked, and `mode` is spelled as in Python.
- `isinstance` of a built-in exception held in a value of unknown type was
  always False.
- A default, dataclass field or comprehension in a class body took a module
  variable where the class has a constant of that name. Enum members can be made
  from earlier ones, and a class constant can be set twice.
- `-x`, `+x`, `~x` and `x + y` use the class's own methods when the type is
  only known while running. `+True` is 1.
- `raise IOError(...)` and a class based on it work.
- `lineno`, `colno`, `pos` and `msg` of a `JSONDecodeError`, the errors of
  `pickle.load`, and `dict()` of lists of unknown type.
- The last digit of a float halfway between two texts.

## Program 6: a schedule document checker (`json`, `os`, `re`, `sys`)

`OpenUnifiedNPU/tools/sched-validate.py`, 1,615 lines. Converts and compiles since 2027-01-01. It first
stopped at `os.environ.get`, added in [the loading work](DEPYLER-ENGINE-LOADING.md). One compile
error was left:

| What | Was |
|------|-----|
| `f(a=1)` for a function with `**extra`, where `extra` goes into a dict of unknown types | the names were always written as plain text, and the Rust did not compile |

Fixed in `gen/call.rs`. Test: `p83_extra_names`.

Then it was run. Its own self-test passes (81 cases), and 5,436 runs on made-up documents, most of
them damaged on purpose, were compared with Python: what it prints, its errors and its exit code.
What differed:

| What | Was |
|------|-----|
| A list or dict looked up in a set or dict (`x in KINDS`, `d.get(x)`, `d[x] = 1`, `{x}`) | `in` **silently** answered False; the others stopped the program where Python raises a `TypeError` that can be caught |
| The position json gives for a broken `\u` escape | one too far; `"\u+123"` was accepted, and half a pair before another escape gave a wrong character |
| A number over 64 bits | stops with `OverflowError`. Not fixed: a known limit |

The test for the first one showed an older and worse fault: the Rust had short names of its own
(`x`, `v`, `d`, `a`, `other`) that hid the program's variables of those names. So
`map(lambda a: a + x, [1, 2])` with `x = 10` **silently** gave `[2, 4]` and not `[11, 12]`. The same
held for `filter`, `dict.fromkeys`, `{**a, key: value}`, `&=`, `-=` and `^=` on sets,
`os.environ[name] = value`, and changing a `bytearray`. Those names are now ones no program has.

Tests: `p84_no_hash`, `p85_short_names`, `p86_json_escapes`.

## Not fixed

This list is from when it was written. Since 2027-01-01, tuples of more
than twelve values and `update(name=value)` work.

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
- Reading a slice of a `bytearray`, adding to one with `+`, looping over it,
  `decode` on it, and giving it to the program's own `bytes` parameter are refused.
- `tell()` in a file of text, `"+"` modes for text, and `st_mode` are refused.
- `io.UnsupportedOperation` is reported as `OSError`.
- What is written to an `"r+b"` or `"a+b"` file reaches the disk at once, so
  another open file can see it sooner than in Python, and in an `"a+b"` file
  `tell()` after a read and a write differs.
- A `range` kept in a value of unknown type prints as a tuple.
- `struct.pack("c", ...)` accepts a `bytearray`, which Python refuses.
- `x += y` on a value of unknown type is refused when a class has its own `__iadd__`.
- An unsigned 64-bit field of 2^63 or more stops the program with an error.
- A stored `dict.get` called with a fallback value is refused, as are other
  container methods kept under a name.
- A tuple of more than twelve values, other than as a `%` argument, does not build.
