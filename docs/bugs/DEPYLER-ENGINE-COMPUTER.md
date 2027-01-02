# DEPYLER-ENGINE-COMPUTER: the simplest stops of the odysseus scripts

**Done:** 2027-01-01

Each of the 116 odysseus scripts stops at the first thing the converter does not know. This took
the scripts that were closest to converting. Each addition was checked by itself against
Python 3.12, and the full tests were run once at the end.

## Added

- **Copying** (`runtime/folders.rs`): `shutil.copy`, `copy2`, `copyfile`, and `copytree` with
  `ignore=shutil.ignore_patterns(...)` and `dirs_exist_ok`. Also the errors `shutil.Error` and
  `shutil.SameFileError`.
- **The computer** (`runtime/system.rs`): `os.chdir`, `os.access`, `platform.machine`, `os.execv`
  and `os.execve`.
- **`sys.executable`** is the Python found on the `PATH`, or `""` if there is none. A converted
  program does not run on Python, so this can be a different one from the one that would have
  run the script.
- **`mimetypes.guess_type`**, with Python's own tables and, as Python does, the types that the
  computer itself lists.
- **`Path.symlink_to`.**

Test: `p87_computer_and_copies`. A wider check of `guess_type` on 1,126 file endings also gave
what Python gives.

## Found by running the scripts

- A path whose type is only known while running lacked `is_symlink`, `is_absolute`, `as_posix`,
  `expanduser`, `parts`, `relative_to`, `is_relative_to`, `write_bytes`, `rmdir` and `symlink_to`:
  the program stopped there. Fixed (`runtime/files.rs`).
- On Windows, starting a program in a folder that does not exist gave `WinError 3`, where Python
  gives `WinError 2`. Fixed (`runtime/process.rs`).
- `Path("nul").exists()` was `False` on Windows, where Python says `True`. Fixed.

Test: `p88_paths_of_any_type`.

Running the other twelve showed these, all fixed on 2027-01-02:

- `json.loads` took only a str. It now takes `bytes` and `bytearray` too, in UTF-8, UTF-16 or
  UTF-32, which it tells apart as Python does (`runtime/json.rs`). Damaged UTF-16 or UTF-32 is
  refused while running. Test: `p89_json_from_bytes`.
- A pattern worked out while running could not have `(?<=...)` or `(?<!...)`. Both work now, and
  need a fixed width, as in Python (`runtime/regex.rs`). Test: `p90_looking_behind`.
- An error in a pattern could not be caught, not even by `except Exception`. It can now, also as
  `re.error`. `[z-a]` and `[\w-z]` are errors now too. Same test.
- A function that checks its own annotation, as in `def f(x: dict): if not isinstance(x, dict)`,
  stopped at the call when given something else. An input that is tested with `isinstance`, or
  passed to `str()`, `int()`, `float()` or `bool()` although it is annotated as that, now takes
  any value (`model.rs`, `gen/module.rs`). Test: `p91_types_asked_about`.

## Not checked

- Making a symbolic link that works. The computer used has no right to make one, so only the
  error was compared.
- `os.execv`, `os.execve`, and everything here on Linux and macOS.

## Still refused

- `os.execv` and `os.execve` on Windows: the program converts, and stops if it gets there.
- An `ignore` for `copytree` other than `shutil.ignore_patterns(...)` written in the call.
