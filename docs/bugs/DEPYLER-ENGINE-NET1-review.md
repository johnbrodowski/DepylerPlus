# DEPYLER-ENGINE-NET1: defects found by review

Contract: `.pmat-work/DEPYLER-ENGINE-NET1-REVIEW/contract.json`.
Tests: `tests/programs/p30_socket_review.py`, `tests/programs/p31_os_errors.py`
and two new cases in the socket refusal test of `tests/programs.rs`.

## Fixed

| Severity | Defect | Fix |
|---|---|---|
| High | A socket taken out of a tuple (`conn, _ = s.accept()`) stayed open until the function ended, so its peer never saw the end of the stream | Temporaries of unpacking and of `a = b = value` are dropped once assigned from (`gen/stmt.rs`). This covers files too |
| High | The usual `select` loop with `outputs = []` lost every socket's type and stopped at `accept()` | `select()` gives each list its own type, known or not (`gen/net.rs`) |
| High | `accept`, `connect`, `connect_ex`, `bind`, `listen`, `setsockopt`, `getsockopt`, `gettimeout`, `getblocking` were missing on a socket whose type is only known at run time | Added (`runtime/net.rs`) |
| Medium | `type(e) is socket.timeout` (and `socket.error`, `socket.socket`) was always False | The test compares with the name `type()` gives |
| Medium | `e.errno`, `e.strerror`, `e.filename` raised `AttributeError` on one-argument errors | Every built-in `OSError` has them, `None` where CPython has `None` |
| Medium | Linux: `select` failed with `EINVAL` when the lists held more entries than `ulimit -n` | One `pollfd` per descriptor |
| Low | `print(type(e))` of `socket.gaierror` and `print(type(s))` of a socket left out the module | `type()` prints the module for both |
| Low | Linux: a second connect after a refused one on a blocking socket gave error 103 | The half-made connection is undone, as a blocking connect does |
| Low | Windows: `recv` after `shutdown(SHUT_RD)` with a time limit raised `BrokenPipeError` | With a time limit, readiness is waited for before each call, as CPython does |
| Low | `OSError(2, "x")` was not a `FileNotFoundError`; three-argument errors printed as a tuple; a failed `open()` had no `errno` | As CPython: subclass from the number, file name kept out of `args` |
| Unsafe notes | Sockets were inherited by child processes; setup failures were ignored; the time limit was only checked when nothing was ready | Non-inheritable; failures raise; the limit is checked on each turn and between the parts of `sendall` |

`ProcessLookupError` and `ChildProcessError` are now known names.

## Refused

- `OSError` (or a subclass) given more than three arguments: on Windows the
  fourth changes the error number and the class.
- `OSError(*arguments)`: it converted and printed the tuple as one argument.
- `setsockopt` of packed bytes on a socket only known at run time.
- On Windows, `errno`, `strerror` and `winerror` of a file error other than not
  found, exists, permission denied or invalid name stop the program: the
  system's number is not Python's.

## Left

- **Not about sockets, silent wrong output:** a typed dict or list passed to an
  untyped parameter is copied, so what the function puts in it is lost. A
  `select` dispatch table (`handlers[s](s, handlers)`) whose callbacks add or
  remove handlers is affected. Annotating the parameter may avoid it (not
  tried). Smallest case, which prints `[1]` for CPython's `[1, 2]`:

  ```python
  def add(box) -> None:
      box.append(2)
  def main() -> None:
      items = [1]
      table = {"a": add}
      table["a"](items)
      print(items)
  main()
  ```

- `del handlers[s]` is refused where `handlers` is untyped.
- `*arguments` to an exception other than `OSError` is still passed as one tuple.
- A program's own subclass of `OSError` has no `errno`, `strerror` or `filename`.
- On Windows `os.remove` and the like show `[Errno 2]` where CPython shows
  `[WinError 2]`, so `strerror` differs too and `winerror` is `None`.
  (Fixed since, in DEPYLER-ENGINE-APPS.)
- A socket held only by a `for` loop variable can close earlier than in CPython.
- `select` with a hung-up socket only in the exception list returns at once
  (from reading the code, not reproduced).
- `EINTR` is not retried and `POLLNVAL` is not checked on Unix, as before.
- macOS and BSD paths were not compiled or run.

## Checked on

Windows with Python 3.12, and WSL (rustc 1.93.1, Python 3.14.4, `ulimit -n 1024`)
for `p30`, `p31` and the Linux-only cases. The setup-failure and inheritance
changes have no test.
