# A name that an import gives, and something to use if the import fails
import functools

from core.tools import later, report

try:
    from core.names import Shape, LIMIT
except ImportError:
    LIMIT = 0

    class Shape:
        sides = 0

        def area(self, a: int) -> int:
            return 0

print(report("secret"), later(), Shape().area(3), Shape.sides, LIMIT)

try:
    from core.names import nothing_like_it as helper
except ImportError as e:
    print("ImportError", e.name)

    def helper(n: int) -> int:
        return n + 1

try:
    from core.missing import other
except ModuleNotFoundError:
    def other() -> str:
        return "own other"

print(helper(1), other())

try:
    from core.names import twice
    SPEED = 2
    WAYS = ["a", "b"]
except (ImportError, ModuleNotFoundError): twice = None; SPEED = 0
else:
    SPEED += 1
finally:
    print("tried")
print(twice(5) if twice is not None else "no", SPEED)

try:
    from core import names
except ImportError:
    names = None
print(names.LIMIT, names.redact("abc"))


def inside(text: str) -> str:
    try:
        from core.names import redact
    except Exception:
        redact = None
    if redact is None:
        return "none"
    return redact(text)


def inside_def(text: str) -> str:
    try:
        from core.names import redact as hide
    except ImportError:
        @functools.cache
        def hide(text: str) -> str:
            return "own"
    return hide(text)


def inside_missing(text: str) -> str:
    try:
        from core.nowhere import redact as hide
    except ImportError:
        def hide(text: str) -> str:
            return "own " + text
    return hide(text)


print(inside("abcdef"), inside_def("abcdef"), inside_missing("abc"))

from core import spin

print(spin("around"))
