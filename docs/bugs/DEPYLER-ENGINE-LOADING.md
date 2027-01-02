# DEPYLER-ENGINE-LOADING: several first stops of the odysseus scripts at once

**Done:** 2027-01-01

The first stops that the most of the 116 odysseus scripts had in common were taken together.
Each was checked by itself against Python 3.12, and the full tests were run once at the end.

## Added

- **Modules load when Python loads them** (`link/lazy.rs`). One of the program's own files that
  runs code can be first imported in a function or block, or can fail at an import of its own
  after running some code. What it did up to there is kept.
- **Modules that stand in for another:** `sys.modules[__name__] = other`, a module `__getattr__`
  that imports a name when asked, `x = importlib.import_module("m")`, and
  `getattr(module, "name", default)` with the name written out.
- **`__file__`** in an imported module.
- **`os.environ`** and `os.getenv`, to read, set and remove.
- **`subprocess`:** `run`, `check_output`, `check_call`, `call` (`runtime/process.rs`).
- **`datetime`:** `timedelta`, `timezone`, and `datetime` with microseconds and zones: `now`,
  `fromisoformat`, `strptime`, `astimezone`, arithmetic and more (`runtime/dates.rs`). Also
  `time.strftime`, `gmtime` and `localtime`.
- **`random`** gives the same numbers as Python for the same seed (`runtime/chance.rs`).
- **Files and folders** (`runtime/folders.rs`): `Path.glob`, `rglob`, `relative_to`, `as_posix`,
  `shutil.which`, `rmtree`, `tempfile.TemporaryDirectory`, `mkdtemp`, `fnmatch`.
- **Small gaps:** `re.escape`, `dict.fromkeys`, `d.update(a=1)`, `parser.exit`, and tuples of more
  than twelve values.

Tests: `p77_environ` to `p82_small_gaps`, `tests/modules/loaded_late`, `tests/modules/moved`, and
five programs in `modules_that_run_code_when_imported_late`. Those five used to be refused.

## Found while checking

Text given to a program with `subprocess.run(input=..., text=True)` had `\n` line ends on
Windows, where Python sends `\r\n`. Fixed before this was finished (`p78_other_programs`).

## Still refused or different

- `subprocess.Popen`. (`sys.executable` was added [later](DEPYLER-ENGINE-COMPUTER.md).)
- A class or function in a late module that needs a value its code makes first.
- `Path.glob` on a path whose type is only known while running, as one from `argparse` is,
  converts and then stops when it gets there.
- A module used as a value, as in `tables = [module_a, module_b]`. Since 2027-01-02
  `getattr(module, name)` works where `name` is the variable of a loop or comprehension over texts
  written out, or over a tuple of them at the top of the file, and nothing else gives it a value.
  The converted program asks which name it is and reads that one. With any other changing name it
  is refused, and so is a default that is not a plain constant where it might be needed
  (`link.rs`: `possible`, `settle_ask`). Tests: `modules_asked_for_one_name_after_another`, and
  `any_name...` in `what_cannot_be_kept_across_modules_is_refused`.
