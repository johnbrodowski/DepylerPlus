# libraries that are not there, and what a program does about it
import json as plain

try:
    import no_such_numbers
    HAS_NUMBERS = True
except ImportError:
    HAS_NUMBERS = False
print(HAS_NUMBERS)

try:
    import no_such_json as fast
except ImportError:
    fast = None
print("plain" if fast is None else "fast")

# the same name from somewhere else
try:
    import no_such_json as json
except ImportError:
    import json
print(json.dumps({"a": [1]}), plain.dumps(None))

try:
    from no_such_maths import root
except ModuleNotFoundError:
    from math import sqrt as root
print(root(16))

# one that is there comes first
try:
    import string as letters
    FOUND = "string"
except ImportError:
    import no_such_letters as letters
    FOUND = "other"
print(FOUND, letters.digits)

# functions and classes of its own; what follows the import is never reached
try:
    from no_such_console.output import Console, strange
    console = Console(width=strange["width"])

    def show(text: str) -> None:
        console.print(f"[bold]{text}[/bold]")

    class Table(Console):
        pass
except (ImportError, OSError) as problem:
    print(type(problem).__name__, problem, problem.name)

    def show(text: str) -> None:
        print("*", text)

    class Table:
        def __init__(self, title: str):
            self.title = title
else:
    print("never")
finally:
    print("looked")
show(Table("numbers").title)


def has_module() -> bool:
    try:
        import no_such_thing.inner
        return True
    except ImportError:
        return False


def pick(want: bool) -> str:
    try:
        if want:
            from no_such_thing import best
            return best()
        return "not wanted"
    except Exception as e:
        return f"{e.__class__.__name__}: {e}"


print(has_module(), pick(True), pick(False))

# only the second is missing
try:
    import math, no_such_second, no_such_third
except ImportError as e:
    print(e, math.floor(2.5))

# an inner try that does not catch it, in one that does
try:
    try:
        import no_such_inner
    except ValueError:
        print("no")
    finally:
        print("cleaned up")
except ImportError as e:
    print("outer", e)

# raised by the program itself
try:
    raise ModuleNotFoundError("gone")
except ImportError as e:
    print(e, isinstance(e, ModuleNotFoundError))

# names that other versions of Python have
try:
    from itertools import izip
    OLD = True
except ImportError as e:
    OLD = False
    print(e.name)
try:
    from collections import Mapping
except ImportError:
    from collections.abc import Mapping
print(OLD, isinstance({}, Mapping))
