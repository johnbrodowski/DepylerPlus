# DEPYLER-ENGINE-IMPORTS: a missing library counted as loaded

**Found and fixed:** 2027-01-01. **Severity:** P0 (a wrong answer without a word)

```python
try:
    import numpy as np
    HAS_NUMPY = True
except ImportError:
    HAS_NUMPY = False
```

The converted program has no `numpy`, but set `HAS_NUMPY` to `True`: an `import` was
written out as nothing at all, so `except ImportError` never ran.

## Fix

Before the conversion, `imports.rs` turns each import that will fail, in a `try` that
catches `ImportError`, into the exception Python raises. The converter then says which
libraries will not be there.

**Which imports fail.** `python312.txt` lists the modules of Python 3.12 and the names in
each, made by `python312.py` from a real Python on Windows and on Linux. So these fail too:
`fcntl` on Windows, `from itertools import izip`, `import __builtin__`, a misspelt name. The
system that converts decides, so convert on the system the program is for. A library with a
stand-in crate does not fail.

**Code that is never reached.** It still has a meaning in Python: an assignment makes a name
local, `yield` makes a generator, `global` holds for the whole function. What does not need
the library is kept. The rest goes, and the names it would have given become variables that
never get a value. So `if HAS_NUMPY: np.mean(x)` converts, and a name read too early raises
what Python raises. What such a name would have made, as in `Fast().go()`, could be
anything.

**Programs of several files** (`link.rs`). An import also fails when the program's own
module is not there, lacks the name, or itself needs a library that is not there; and so does
`from .x import y` in the file that is run.

**Callers.** An import in a function without a `try` raises if some `try` in the program
names `ImportError` around a call.

## Found on the way, also fixed

- An import inside a class's method, a loop, `with`, `else` or `except` was not known.
- A module variable read before it is set raised `UnboundLocalError`, not `NameError`.
- A `lambda` that only raises or exits did not compile.
- `name=` and `path=` of an `ImportError` were dropped.
- `if TYPE_CHECKING:` was refused.

Three reviewers compared about 225 small programs with Python, which found most of this.

Tests: `p69_missing_libraries`, `p70_what_never_runs`, `modules_that_fail_to_import`.

## Left

- `with torch.no_grad():`, `model(x)` and `model.size = 3`, on what a missing library
  would have made, are refused, with the line.
- An import that fails where nothing in the program catches `ImportError` still counts as
  having worked, so that an unused import does not stop a program.
- `cannot import name` gives the module but not its file, which Python adds.
- A statement that imports a module of the program and a missing one, `import a, b`, loads
  neither.
