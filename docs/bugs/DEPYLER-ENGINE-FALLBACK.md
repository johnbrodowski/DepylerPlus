# DEPYLER-ENGINE-FALLBACK: a fallback definition beside an import

**Done:** 2027-01-01. **Severity of what was found:** P0 (wrong answers without a word)

44 of the 116 odysseus scripts stopped at one place, in `routes/model_routes.py`:

```python
try:
    from core.log_safety import redact_url as _redact_url_for_log
except ModuleNotFoundError:
    def _redact_url_for_log(url): ...
```

The name was refused as "both imported and defined". Now the import is followed while
converting: if it works, the name is what was imported, and if it fails, the definition.

## Added

- A `def` or `class` in the handler of a `try` around an import of the program's own files, also
  with `import *`, inside other blocks, and in a chain of such attempts.
- A definition that replaces an imported name further down, when nothing that runs in between
  uses the name.
- An import in a function for a name that is declared `global`, or that is also a variable or
  parameter of that function.

Whether something in between uses the name is worked out in `link/loading.rs`. It follows the
modules in the order Python loads them, with the functions and methods they call on the way.
If it cannot be sure, the program is refused.

## Found and fixed

Four reviewers, in two rounds, compared about 435 small programs of several files with Python
3.12. Most of these faults were older than this change:

| What | Was |
|------|-----|
| `pi = 1.0`, later `from math import pi`, also in a program of one file | the first value stayed; now refused |
| `from json import dumps, nothing`, caught | `dumps` was lost too, though Python has given it by then |
| an imported name used by a function that runs before the definition replacing it | the later definition was used; now refused |
| modules that import each other, where one is asked for a name it does not have yet | the later value was used; now refused |
| an import two blocks deep, and one in a function for a `global` name | the name kept its old value |
| a module that prints, and then fails at an import of its own | the print was lost; now refused |
| a module first imported in a function, that copies what the program has changed by then | copied too early; now refused |
| `from settings import *`, where a setting is only made on some systems | the program's own default was lost; now refused |
| `ITEMS = list(steps)` in a module, never used, where `steps` is a generator | left out, with what the generator prints |

Tests: `tests/modules/backup`, `tests/modules/backup_deeper`, `p75_half_an_import`,
`p76_half_an_import_unused`, and 28 refused programs.

## Still refused or different

Two things refused here, a module first imported in a function and one that fails after running
some code, were added later the same day: see [the note](DEPYLER-ENGINE-LOADING.md).

- `try: import fast` / `except ImportError: fast = None`, then `if fast is not None`, for a module
  of the program's own: "used as a value".
- The program's own `def work`, then `try: from fast import work` / `except ImportError: pass`.
- `from base import run`, `_run = run`, then a `def run` that calls `_run`.
- A plain value read before its line has run, where the program catches the `NameError` or
  `AttributeError`: the value is there already. This is so in one file as well.
- A class and a function of the same name in one file: the Rust does not compile.
