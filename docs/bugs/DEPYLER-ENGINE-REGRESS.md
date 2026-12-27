# DEPYLER-ENGINE-REGRESS: class support refused programs that used to work

Severity: P0. Baseline: commit 43028545.

## Root cause

The new class support refused a form whenever the source contained it, not only
when the output would differ from Python: any special method Python calls on its
own, any abstract method left over, any name defined as two kinds of member, any
class shown as text, any assignment through a subclass. It also dropped support
for decorators that change nothing and for some `isinstance` forms.

## Fix

Each refusal now either does what Python does or fires only where the program
would reach the difference:

- special methods: refused only if the program could make Python run them
- abstract classes: `TypeError` raised when the object is created
- one name as method, static method, property or value: chosen by the object's class
- class attribute assigned through a subclass: the subclass gets its own
- printing a class, classes held in variables, `__iadd__` and the like: implemented
- identity decorators, `atexit.register`, `typing_extensions` decorators: kept
- copies of class methods for subclasses: only those used are written

## Second pass

Two more programs that the baseline got right were refused:

- `@lru_cache(maxsize=None)` (any decorator called with settings) on a module
  function, and `@typing.no_type_check`
- a `__del__` that only cleans up: closes the object's own file or socket, or
  calls its own methods that do nothing else can see

A `__del__` that does anything else, such as printing or changing another
object, is still refused. Test: `tests/programs/p53_harmless_extras`.

## Still stops at run time

- reading a name without calling it, on an object whose class has a value there
  while related classes have a method
- `isinstance` against something held that is not a class

## Known wrong output that the baseline also has (not changed here)

- `isinstance(ValueError(), Exception)` answers False when the value's type is
  only known while running
- `unittest.main()` reports to standard output; Python uses standard error

## Tests

`tests/programs/p50_unused_special_methods`, `p51_one_name_many_kinds`,
`p52_classes_as_values`, and in `tests/programs.rs` the refusal tests and
`the_decorators_of_typing_extensions_change_nothing`.
