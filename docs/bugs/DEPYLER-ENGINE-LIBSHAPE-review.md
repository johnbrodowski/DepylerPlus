# DEPYLER-ENGINE-LIBSHAPE review

General features a library needs, on the way to converting the `irc` chat test.

## Offered

- Calling an instance with `__call__`; `callable()` of one.
- `other = method` in a class body (`__call__ = connect`). The method is written
  again under the new name, so overriding one name leaves the other.
- `del obj.name` for an attribute a method sets. A later read raises
  `AttributeError`; a class attribute of the same name shows again.
- `bytes % values`.
- Local modules (`src/link.rs`, replacing `bundle.rs`): each keeps its own names,
  packages run their `__init__.py`, `import *` follows `__all__`, and from an
  imported module only what can be reached is taken. A statement that could have
  an effect at import time is always taken, in Python's order.
- `alias/n4_alias.py`: functions expecting different things can share one place.
  Two causes: a lambda that failed while types were still being learned kept the
  rest of the block from being seen, and a function value was written to the
  other function's parameter types.

## Refused at conversion time

A module used as a value; setting a module attribute; `eval`, `exec`,
`globals()` in an imported module; `__doc__`, `__file__` there; a module
`__getattr__`; importing a module that runs code from inside a function or
block; `from m import x` of a name that changes later; `del` of a property, a
method or a data class field; another name for a method with computed defaults
or nested definitions; `type(x) is C` where two classes are named `C`.

## Known differences and limits

- An instance with `__call__` kept in the same place as a plain function is
  refused ("calling a value of type Any").
- Two modules' classes of one name print as Python prints them, but both show
  `__main__` as their module, as all classes do in this engine.
- A definition that is left out is not checked: a mistake in it that would
  raise while importing is not reported.
- `bytes %` with `%(name)s` or an object with `__bytes__` stops the program.

## Found and fixed in review

Each gave a result different from Python's without saying so:

- `from a import f` then `from b import f`, or a name defined and later
  imported: every use saw the last one.
- A name imported and then assigned in the program itself was never given the
  imported value.
- A module-level read of a property was left out when its result was unused.
- `__all__.append(...)` was ignored by `import *`, which is now refused for such
  a module.
- `:=` at module level did not count as giving the module a value.
- A class attribute was renamed when the module had a clashing name, which
  stopped the conversion.

Now refused: a name that is both imported and defined by `def` or `class` in one
module, and an import that turns a function or module name into something else.

## Checked

`tests/programs/p37_callables.py`, `p38_mixed_callables.py` and
`tests/modules/shop`, `tests/modules/rebind` (output from CPython 3.12 on Windows), the refusals in
`tests/programs.rs`, and the engine's test suite (54 passed).

## `irc` chat test

Still does not convert. It stops first at the module `__getattr__` of
`dateutil.tz`. Behind that, in approximate order: `globals()`, `eval` and
`__doc__` in `typing_extensions.py`; `__doc__` in `dateutil.parser`; imports of
code-running modules inside `if` or `try`; unsupported base classes
(`Sequence`, `contextlib.suppress`, `Protocol`, `tuple[str, ...]`,
`datetime.tzinfo`, `type`, `dict[K, V]`, `datetime.datetime`); classes defined
inside functions and some class-body statements. More may follow.
