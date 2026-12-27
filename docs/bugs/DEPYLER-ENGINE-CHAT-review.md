# DEPYLER-ENGINE-CHAT review

Making the `irc` chat test convert. It does not yet.

## Added

- Built-in stand-ins (`src/standins/`), used when the program's folder has no
  module of that name or has the real library. A module of the program's own is
  converted as written.
  - `typing_extensions`: its labels, taken from `typing`.
  - `dateutil.tz.gettz` for a fixed list of zone names. A zone can be kept,
    passed around and compared with itself. Time zone rules are not built in:
    `utcoffset`, `tzname`, `dst`, `repr`, comparing two zones or an unlisted
    name stop the program with a message.
  - `dateutil.parser`: offers nothing; a use of it is refused.
- `@final` on a class.
- A `typing.Protocol` class of stubs only is a type label. `isinstance` with it
  is refused.
- An unused class whose body has `re.compile`, `range` or `hash` of written
  values is left out.

## Fixed in review

- A bare `except` caught the stand-in's refusal and the program went on. The
  refusal now ends the program where it is; no `except` or `finally` runs.
- `isinstance` with `collections.abc` or `typing` `Iterable`, `Sequence` and
  `Mapping` answered `False` for lists, strings and dicts. It now answers as
  Python does for built-in values. A program's own object, the other classes of
  those modules, `numbers` and `types` are refused (these also answered `False`).
- A class that defines `__eq__` and no `__hash__`, and a dataclass that is not
  frozen, could be put in a set or used as a key. It now stops with `TypeError:
  unhashable type`. Like other unhashable values, no `except` takes it.
- A stub-only `Protocol` whose method had a computed default was dropped, so
  the default never ran. It is now refused.

## Found, not fixed

- `class N(NamedTuple)` is refused, so `typing_extensions.NamedTuple` is too.
- An unused class is left out even if a written value in it would raise (an
  invalid `re.compile` pattern, `range(1, 2, 0)`).

## What stops the chat test now

`jaraco/context`: `class suppress(contextlib.suppress, contextlib.ContextDecorator)`.

Looking past it by stubbing classes in a scratch copy, what reachable code still
needs includes:

- `datetime`: `tempora` subclasses `datetime.datetime` and uses `timedelta`,
  `timezone.utc`, `now(tz)` and `fromtimestamp`. The engine has no `timedelta`,
  no time zones and no subclassing of `datetime`. **Needs a decision.**
- Base classes `contextlib.suppress`, `contextlib.ContextDecorator`,
  `collections.abc.Mapping`, `dict[K, V]` (with `dict.__init__`),
  `tuple[str, ...]`, and likely others behind these.
- Class bodies: `type(...)()`, nested classes, class attributes holding classes
  or `Item(0)`, `__rmul__ = __mul__`.
- `vars()`, `setattr`, decorators made by calls (`apply(...)`,
  `ExceptionTrap(...).passes`).

About 165 top-level statements (3,900 source lines) of the libraries are
reached; many are never run by the chat but must still convert.

## Checked

`tests/programs/p39_library_shapes.py`, `p40_abstract_and_hash.py`, `tests/modules/standin` (output from
CPython 3.12 with the real libraries), `tests/modules/own_dateutil`, the
refusals in `tests/programs.rs`, and the engine's test suite.
