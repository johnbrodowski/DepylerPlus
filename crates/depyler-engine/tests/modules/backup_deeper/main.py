# Names that imports give deeper down, in functions, and that are replaced later
import sys

LIMIT = 1
if len(sys.argv) > 0:
    try:
        from conf import LIMIT
    except ImportError:
        pass
print(LIMIT)

try:
    from nowhere import LEVEL
except ImportError:
    try:
        from conf import LEVEL
    except ImportError:
        LEVEL = 0
print(LEVEL)

try:
    from nowhere import scale
except ImportError:
    try:
        from conf import scale
    except ImportError:
        def scale(x: int) -> int:
            return -x
print(scale(4))

try:
    from conf import *
except ImportError:
    def size() -> int:
        return 0
print(size(), NAME)
NAME = NAME + " and main"
print(NAME)

TEXT = ""
try:
    from conf import NAME as TEXT
except ImportError:
    TEXT = """one
two"""; extra = 2
print(TEXT)

COUNT = 0


def load() -> None:
    global COUNT
    from conf import LIMIT as COUNT


def loaded() -> int:
    return COUNT


print(loaded())
load()
print(loaded())


def chosen(level: int | None = None) -> int:
    if level is None:
        from conf import LEVEL as level
    return level * 10


print(chosen(), chosen(7))


def doubled(text: str, ok: bool) -> str:
    try:
        from conf import scale, size
        n = scale(int(text))
    except Exception:
        n = -1

        def size() -> int:
            return 1000
    if ok:
        from conf import scale
    else:
        def scale(x: int) -> int:
            return x + 100
    return f"{n} {size()} {scale(n)}"


print(doubled("4", True), doubled("x", False))

ROOM = 0
try:
    from conf import LIMIT as ROOM, scale as grow, absent
except ImportError:
    absent = "none"
print(ROOM, grow(5), absent)

import steps

print(steps.TOTAL)

try:
    from pack import nothing_here
    FOUND = True
except ImportError:
    FOUND = False
print(FOUND)

from ring import after, ringing

print(ringing(), after())

from shapes import Point, Started, label, make


def show(p: Point) -> str:
    return p.text()


started = Started()
print(started.n)


class Point:
    def __init__(self, x: int, y: int) -> None:
        self.x = x
        self.y = y

    def text(self) -> str:
        return "second " + str(self.x) + str(self.y)


def label() -> str:
    return "from main"


print(show(make(1)), Point(2, 3).text(), label())
