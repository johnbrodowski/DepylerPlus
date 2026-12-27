# DEPYLER-ENGINE-CLASSES

Making classes work in general in `depyler-engine`.

## Added

- Several parents, with Python's C3 order over the program's classes and the
  built-in ones (`src/mro.rs`). Classes joined by inheritance are one Rust type.
  `super()` goes to the next class in the order of the object's class, so one
  `super()` call may be a `match` over classes. `super(C, self)` is followed.
- `isinstance` and `issubclass` with several parents; exception classes with
  mixins and with two built-in exception parents.
- What Python rejects is refused: an inconsistent order, a parent written twice,
  instance layout conflicts (built-in types and `__slots__`).
- `with` on the program's own objects (`__enter__`, `__exit__`).
- Module-level decorators, including objects with `__call__`.
- `self` in a function written inside a method.
- A class of the program stored where its type is not followed (a tuple of
  two classes) can be named (`__name__`) and compared; showing it or calling a
  method of it stops the program with a message.
- Classes written in class bodies, and in functions.
- From the standard library's own `contextlib.py`, `nullcontext` and `closing`
  now convert and run when cut out into a module of their own.

## Silent differences found and fixed

These converted and then behaved differently from Python. Most were there before
this ticket.

| Program did | Converted program did | Now |
|---|---|---|
| decorated a module-level function | ignored the decorator | runs it |
| called an inherited class method on a subclass | `cls` was the base class | `cls` is the subclass |
| printed a class (`print(A)`) | printed `None` | refused |
| kept a class where only the run knows which | stored `None` | keeps which class |
| `isinstance(x, kinds)` with the classes in a variable | answered `False` | refused |
| `Sub.n = 2` where `n` comes from a base | changed the base's value | refused |
| read an attribute a subclass `__init__` never set | gave a default or stopped uncatchably | `AttributeError` |
| defined `__del__`, `__get__`, `__set_name__`, `__iadd__` and the like | never called them | refused |
| created a class with abstract methods left | created it | refused |
| ran unittest with inherited or mixed-in tests | did not run them | runs them |
| called an overridden static method through a base-typed object, `self` included | ran the base's | runs the object's class's |
| called a static or class method on a temporary (`A().f()`) | never made the object | makes it |
| overrode a method with a static method, a property or a value, or the reverse | the declared class chose which kind | refused |
| set `self.run` on objects whose class has a method `run` | went on using the method | refused |
| set an attribute in one parent that is a class value of another | a variable of that other parent read the class value | reads the object's |
| hashed a plain subclass of a changeable dataclass | gave a hash | stops with `TypeError` (not catchable) |

## Refused

- Two different inner classes, or an inner class and another name, spelled alike.
- A class in a function that uses the function's variables, has class
  attributes, or is named in `isinstance`, `issubclass` or `except` (Python
  makes a new class at each call).
- A built-in type's parent hiding a later parent's method.
- A dataclass in front of a parent's `__init__`, `__repr__` or `__eq__`.
- An `__exit__` that may stop an exception around a block that always leaves.
- In `__exit__`, the type and traceback beyond `is None` and `issubclass`.
- `super().m()` to a class method that uses `cls`, where `cls` could be lost.
- One name as two kinds (method, static method, class method, property, value)
  in one method resolution order, or both a method and an object attribute.

## Known differences left

Found by reading the code; not fixed here and not new in this ticket.

- `functools.lru_cache` and `cache` are dropped, so a cached function with side
  effects, or one that returns a new object, runs and makes it every time.

## Not done

- Using a class that is only known while running: calling it, `isinstance` or
  `except` with it, its class attributes. Built-in exception classes kept as
  values.
- Passing `*args, **kwargs` through a wrapper.
- `with a, b:` for the program's own objects.
- A class value in a class body used through an object (`self.kind()`).
- `contextlib` as a whole, so it is not included in the crate.

## `contextlib.py`

| Part | Stops at |
|---|---|
| `nullcontext`, `closing` | converts |
| `suppress` | `issubclass(exctype, self._exceptions)`: exception classes as values |
| `ContextDecorator` | `return func(*args, **kwds)` |
| `contextmanager` | the above, then `gen.throw`, `__traceback__`, `__context__` (not probed past the first) |

## `_pydatetime.py`

Probed by blanking each refused statement in a scratch copy, 14 steps: a class
based on `tuple`; `__new__`, `fromtimestamp`, `isoformat`, `replace`, `_cmp`,
`_getstate` and `__setstate` overridden with other parameters; `math.modf`;
`object.__new__`. There are more behind these. `__new__` alone needs a design.

## What stops the chat test

`jaraco/functools`, line 340: a class with `__get__`. The converter used to
ignore `__get__`; it now refuses it, so this is met first. Behind it, `jaraco/context`:
`class suppress(contextlib.suppress, contextlib.ContextDecorator)`, whose
parents need exception classes as values and `*args, **kwargs` forwarding. Then,
as before, `datetime` subclassing.

## Checked

`tests/programs/p41`-`p49` (output from CPython 3.12) and the refusals in
`tests/programs.rs`.

An adversarial review followed, comparing small programs with CPython (method
resolution order, `super()`, `__init__` chains, `isinstance`, `except`, `with`,
attribute lookup). It found the last six rows of the table above. The engine's
suite then ran once: 70 passed, 0 failed. The dataclass hashing fix came after
that run; it was checked by name with the tests it touches (6 passed), not by
another full run.
