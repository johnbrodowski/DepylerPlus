# DEPYLER-ENGINE-THREADS review

Converted programs can use `threading`, `queue.Queue` and `socketserver`.

## Design

One thread runs converted code at a time (`runtime/thread.rs`), as under
CPython's global lock, because values use `Rc` and `RefCell`. The turn is given
up while waiting (socket, lock, event, queue, join, sleep, input, server loop)
and, after 5 ms with another thread waiting, at the start of a `while` or `for`
loop body. Module variables, class attributes, defaults, logging and warning
setup and the random seed are one per program.

## Offered

- `Thread(target, name, args, kwargs, daemon)`; subclasses with `run`; `start`,
  `join`, `is_alive`, `name`, `daemon`; `current_thread`, `active_count`
- `Lock`, `RLock`, `Semaphore`, `BoundedSemaphore`, `Event`
- `queue.Queue` (items come back as values of unknown type), `Empty`, `Full`
- `TCPServer`, `ThreadingTCPServer`, subclasses with `ThreadingMixIn` and class
  settings, `serve_forever`, `shutdown`, `server_close`, `with`
- `BaseRequestHandler`, `StreamRequestHandler` (`rfile.readline/read`,
  `wfile.write/flush`)

## Refused at conversion time

`Timer`, `Condition`, `Barrier`, `local`, UDP servers, a lambda as a thread
target, `args`/`kwargs` not written out, a server subclass with methods or
attributes of its own (so no `self.server.<own state>`), a handler with its own
`__init__`, looping over `rfile`.

## Known differences

- The turn changes only at loops and waits. A `__repr__` that loops or waits
  while a container holding the object is printed, and another thread changing
  that container, stops the program with a borrow error.
- Two threads running the same generator stop the program (Python raises
  `ValueError`).
- Tracebacks have no file and line, as elsewhere in this engine.

## Checked

`tests/programs/p34_threads.py` and `p35_socketserver.py`, output taken from
CPython 3.12 on Windows. Not built or run on Linux or macOS.

## Second review: found and fixed

- `connect` kept the turn while it waited. With more clients connecting at once
  than the server's listen queue holds, and the server in the same program, the
  server could not accept: clients got `ConnectionRefusedError` and the program
  hung. It now gives up the turn while it waits.
- `print(thread)` wrote a plain object address. It now writes what Python does,
  `<Thread(name, started daemon N)>`, for `Thread`, its subclasses and the main
  thread. The number is this program's own, not the system's thread id.
- A generator left inside an `except` block in a thread kept a record that was
  dropped after the thread had given up the turn (a race on a reference count).
  It is now dropped first. Found by reading; no test reproduces it.

Tests for the first two: `tests/programs/p36_thread_edges.py`.

Also seen, not changed: `len()` of a list being sorted by another thread gives
its length (Python gives 0); a `Thread` subclass without `__init__` is refused
when given `name=` or `daemon=`. A loop in `__eq__`, `__lt__` or `__hash__`
could stop the program with a borrow error in the same way as `__repr__` below
(untested).
