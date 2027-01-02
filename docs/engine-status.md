# DepylerPlus engine: where it stands

As of 2027-01-02. This covers the new engine, `crates/depyler-engine`. Each
line under "What does not work" was tried with a small program on 2026-12-27
to 2027-01-02, unless it says otherwise. It lists what is known, so
there will be more that nobody has run into yet.

## What works

- **132 of 132** engine tests pass. Most convert a Python program, compile it, and
  compare what it prints with Python 3.12. The rest check that something
  unsupported is refused with a clear message.
- `examples/mini_sql.py` and `examples/mini_excel.py` print exactly what Python
  prints. `examples/mini_git` does too, apart from the `unittest` report, which
  goes to standard output and leaves out the time taken.
- Six scripts from other people's projects were taken one at a time until each
  converted, compiled and matched Python:

| # | Script | Lines | Compared with Python |
|---|---|---:|---|
| 1 | `nnapi-matrix-validate.py`, a JSON document checker | 419 | Its own self-test. Reading a document from a file was not tried |
| 2 | `profile-summary.py`, a profiling-log summary | 175 | A sample log |
| 3 | `cooperative_sweep_table.py`, a benchmark table writer | 251 | Sample files |
| 4 | `camtable.py`, a camera table writer | 222 | 20 command lines, output files included |
| 5 | `truncate_gguf.py`, which shortens an AI model file | 259 | 65 command lines and a 70 MB file, output files byte for byte |
| 6 | `sched-validate.py`, a schedule document checker | 1,615 | 5,436 runs on good and damaged documents; only those with a number over 64 bits differ |

Scripts 1, 3 and 6 are from [OpenUnifiedNPU](https://github.com/quanliew28/OpenUnifiedNPU),
the others from [baremetal.llm](https://github.com/quanliew28/baremetal.llm).

A large web app, odysseus, was also tried to see how far it gets. Its main
program is refused. Of its 116 scripts that run on their own, 30 convert and
compile. The 8 newest, which make web requests, have not been run yet. The other 22 were compared with Python on made-up files and databases: 1,879 of 1,918 command
lines match, and in the other 39, on damaged input, both stop with differently
worded errors. Whole numbers over 64 bits were left out of the random input. See
[the notes](bugs/DEPYLER-ENGINE-ODYSSEUS.md).

## What does not work

### Gives a different answer without saying so

These matter most, because nothing warns you.

| Python | What the converted program does |
|---|---|
| `round(12345, -2)` | Ignores the `-2` |
| `10.0 ** 400` and `0.0 ** -1` | Gives `inf` instead of an error |
| `-5.0 // float('inf')`, and `divmod` with infinity | Gives `nan` |
| `/`, and comparing a whole number with a float, above 2^53 | Slightly wrong |
| `math.floor` and `math.ceil` of a whole number above 2^53 whose type is only known while running | Slightly wrong |
| A function with `lru_cache` or `cache`, called both as `f(1)` and as `f(n=1)` | Counts these as one call, where Python runs the function for each |
| A function given to a function with `cache`, as in `apply(double, 2)` | Counts as a new one each time, so the cache never helps and keeps growing |
| An object whose class has its own `__eq__`, beside a value of another type, as in `Money(3) == 3` | Says False without asking `__eq__` |
| `int(x)`, `len(x)` or `x + "a"` where `x` turns out to be `None` | The right exception, with another text |
| `raise ValueError(*parts)` | The parts arrive as one value |
| Printing a `range` whose type is only known while running | Prints as a tuple |
| An import that fails where nothing in the program catches `ImportError` | Counts as having worked, where Python stops |
| A plain value at the top of a file, read before its line has run, where the program catches the `NameError` | Gives the value |
| A whole number beside a float in one list, dict or `Counter`, as in `[1, 0.5]`, picked by `1 if c else 0.5` or by `getattr(module, name)`, or given to something that is a `float` in its annotation or is given a float elsewhere. A database then stores a float | Becomes a float, and prints as `1.0` |
| `...` used as a value | Becomes `None` |
| A generator given to `extend` that looks at the list it extends | Sees the list as it was at the start |
| `hash()` of a tuple, a fraction or `None` | Gives another number than Python's |
| `x in d` where `x` is a set | Says False instead of raising an error |
| Half of a character pair in JSON, as in `"\ud83d"` alone | Becomes the "unknown character" sign |
| Printing `d.keys()`, `d.values()` or a `frozenset` | Prints a plain list or set |

Also known, and not tried again that day: `struct.pack("c", ...)` accepts a
`bytearray`; what is written to an `"r+b"` or `"a+b"` file reaches the disk
sooner than in Python; `io.UnsupportedOperation` is reported as `OSError`; a
socket held only by a loop variable can close early.

### Converts, then stops while running

- Whole numbers are 64-bit. A bigger one stops the program with
  `OverflowError`, and a program's own `except OverflowError` catches that. This
  includes one in JSON, and a whole digest as in `n = int(digest, 16)`, though
  `int(digest, 16) % 100` works. The smallest 64-bit number `// -1` is reported
  as a division by zero.
- An input annotated as one type and given another, as in `def f(row: dict)` called with a str
  from a JSON file. It stops at the call with a `TypeError`, where Python goes on until the value
  does not fit. A function that checks the input with `isinstance` does get it.
- A loop over an object with its own `__iter__`, when its type is only known
  while running.
- `errno` and `strerror` of a program's own subclass of `OSError`.
- `|` between a dict read from JSON and another dict.
- A set used as a key or set member: Python's `TypeError` cannot be caught. (For a list, dict, deque or an
  object that has no hash it can.) Given to a function with `cache`, a set is accepted, where Python raises.
- An object of a `class S(str)` in a place for any value or for a `str`: its text methods, `+` and `<`.
- A method of an enum's own, called on a member whose type is only known while running.
- `csv.writer` kept in a name that held something else before.
- `%` on bytes with names, as in `b"%(a)s"`.
- An unsigned 64-bit field of 2^63 or more, read with `struct`.

### Converts, but the Rust does not compile

- A plain number above 32 bits used where nothing gives its type, as in
  `print(5000000000)`.
- `sum()` of tuples with `()` to start from.
- A class defined twice, a class and a function of one name, or a function whose name is
  later given another value.
- A function inside a function whose default names a module variable.

### Refused with a message

- **Language:** `match`, `async`, `class N(NamedTuple)`, `with a, b:` for the
  program's own objects, descriptors (`__get__`), a decorator that passes on
  `*args, **kwargs`, calling a class or object held in a list, exception classes
  as values, `getattr` with a name worked out while running (but see [a loop over names written out](bugs/DEPYLER-ENGINE-LOADING.md)), and slicing a
  `bytearray`.
- **Missing libraries:** using one without a `try` that catches `ImportError`, and
  a class based on one outside that `try`.
- **Imports:** a name the program has already given a value and then imports from a library,
  as in `pi = 3` and later `from math import pi`; a class or function that needs a value made by the
  code of a file first imported inside a function or block; `try: import fast` / `except ImportError: fast = None` for a file of the
  program's own; `del` of a name.
- **Values whose type is only known while running**, which includes all that a missing
  library would have made: using one in `with`, calling it, and setting an attribute on
  it, as in `with torch.no_grad():` and `model(x)`.
- **Values:** a dict holding functions and `None` together stops when it runs,
  and `e.__class__` does too.
- **Calls with `*`:** `zip(*rows)`, `range(*r)`, `sum(*r)`, `os.path.join(*parts)`, `f(*row)` and `f(**row)` for a function with fixed parameters. `max` and `min` take one.
- **`sqlite3`:** `create_function`, `register_adapter`, `Binary`, `detect_types`, `backup`, `del db`, `with db, other:`, a class based on `sqlite3.Connection`, a class with `__conform__`, and a `sqlite3.Row` where the program says `dict` or `tuple`, which stops when it runs. What works is in [the note](bugs/DEPYLER-ENGINE-SQLITE.md).
- **Enums:** a text or number enum with its own `__eq__`, `__lt__`, `__bool__`, `__len__`, `__hash__` or `__format__`, and an enum based on another one.
- **Caches:** `cache_info`, `cache_clear`, and a size for `lru_cache` that is not written as a number.
- **`urllib`:** `urlretrieve`, `install_opener`, `context=`, handlers other than `ProxyHandler`, `file:`, `ftp:` and `data:` addresses, host names that are not plain ASCII, `encoding=`, and data to send that is not `bytes`. What works is in [the note](bugs/DEPYLER-ENGINE-WEB.md).
- **Library:** `gzip`, `subprocess.Popen`, `os.execv` on Windows, `hmac`, `pickle.loads`,
  `copy.deepcopy`, `io.StringIO`, `Decimal`, `statistics`, `zlib.crc32`,
  `contextlib.contextmanager`, `int.from_bytes`, `io.BytesIO`, `dataclasses.asdict`,
  `os.walk`, a `hashlib`
  function kept in a name, list or dict, `sha3` and `blake2` hashes, `argparse` subcommands, and text files that are
  not UTF-8.
- **Calls:** `defaultdict(int, d)`, `Counter(**names)`, `allow_nan=`, `cls=` and
  `skipkeys=` in `json.dumps`, `**options` for a library function, `del row["k"]` on a
  value of unknown type, `get = d.get` then
  `get(key, other)`, and a `functools.partial` called both with and without an
  optional argument.

The `depyler transpile` command then tries the previous engine, and says so. What
that makes of these was not checked.

### Smaller gaps, from the notes

Written down when they were found, and not tried again on 2026-12-27.

- **Refused:** in `argparse`, argument groups, mutually exclusive groups,
  `parse_known_args`, `set_defaults` and assigning to `args.x`; adding to a
  `bytearray` with `+`, looping over it, `decode` on it, and passing it to a
  `bytes` parameter; `tell()` and `"+"` modes on text files; `st_mode`; `errors=`
  on `Path.read_text`; `x += y` on a value of unknown type when a class has its
  own `__iadd__`; one name used in a class as two kinds of thing, such as a method
  and a value; a `Thread` subclass without `__init__` given `name=` or `daemon=`.
- **Stops while running:** `sort(key=...)`, `is_integer`, `Path.glob` and similar on a
  command-line argument value; two
  threads running the same generator; a `__repr__` that loops while another thread
  changes the container being printed.
- **Different from Python:** on Windows, printed lines end in `\n` where Python
  writes `\r\n`; text files are always read as UTF-8, where Python
  3.12 on Windows uses the system's own encoding unless told; error reports have no
  file and line; every class says it belongs to `__main__`; an unused definition is
  left out, so a mistake in it is not reported; `len()` of a list while another
  thread sorts it; `select` with a hung-up socket only in the exception list.

## What is next

1. Two scripts are left from the list. Each stops here first, and there may be
   more behind it:

   | Script | Lines | Stops at |
   |---|---:|---|
   | `trace_summary.py` | 339 | `gzip.open` |
   | `gen-cjk-font.py` | 161 | A text file that is not UTF-8 |

2. The chat test, a program using the `irc` library, does not convert. It needs
   descriptors, exception classes as values, passing on `*args, **kwargs`, and
   subclassing `datetime`.
3. Fixing the silent differences in the first table above.
4. Later, once those tests pass: fetching public GitHub projects by itself.

Not run on this work: the `depyler` program's own tests, the full `depyler-core`
suite, and `clippy`. The engine has not been tried on macOS, and
only parts of it on Linux.

## Details

What was found and fixed, by piece of work:
[real programs](bugs/DEPYLER-ENGINE-APPS.md),
[classes](bugs/DEPYLER-ENGINE-CLASSES.md),
[after classes](bugs/DEPYLER-ENGINE-REGRESS.md),
[library shapes](bugs/DEPYLER-ENGINE-LIBSHAPE-review.md),
[chat test](bugs/DEPYLER-ENGINE-CHAT-review.md),
[threads](bugs/DEPYLER-ENGINE-THREADS-review.md),
[sockets](bugs/DEPYLER-ENGINE-NET1-review.md),
[shared containers](bugs/DEPYLER-ENGINE-ALIAS-review.md),
[bytes](bugs/DEPYLER-ENGINE-BYTES-review.md),
[large numbers](bugs/DEPYLER-ENGINE-SHIFT-silent-wrap.md).
Those were true when written. Where one disagrees with this page, this page is newer.
