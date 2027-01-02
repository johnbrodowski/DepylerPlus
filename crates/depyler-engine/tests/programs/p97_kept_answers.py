"""Functions that remember what they gave, and enums that are texts or numbers too."""
import functools
import json
from enum import Enum, IntEnum
from functools import cache, cached_property, lru_cache
from typing import Any


@lru_cache(maxsize=None)
def fib(n: int) -> int:
    return n if n < 2 else fib(n - 1) + fib(n - 2)


@lru_cache(maxsize=2)
def small(name: str, times: int = 1) -> list[str]:
    print("working on", name, times)
    return [name] * times


@cache
def nothing() -> None:
    print("once")


@functools.lru_cache
def loose(value):
    print("asked", repr(value))
    return [value]


@lru_cache(maxsize=0)
def never(n: int) -> int:
    print("again", n)
    return n


@lru_cache()
def fails(n: int) -> int:
    print("trying", n)
    if n > 1:
        raise ValueError("too big")
    return n


class Box:
    made = 0

    def __init__(self, size: int) -> None:
        self.size = size

    @cached_property
    def parts(self) -> list[int]:
        Box.made += 1
        print("making parts")
        return list(range(self.size))

    @lru_cache(maxsize=8)
    def scaled(self, by: int) -> int:
        print("scaling", self.size, by)
        return self.size * by

    @staticmethod
    @cache
    def shared(n: int) -> dict[str, int]:
        print("sharing", n)
        return {"n": n}


class Kind(str, Enum):
    FILE = "file"
    FOLDER = "folder"

    @property
    def title(self) -> str:
        return self.value.title()


class Level(IntEnum):
    LOW = 1
    HIGH = 5


def describe(kind: Any) -> str:
    return "a file" if kind == "file" else "something else"


def main() -> None:
    print(fib(80))
    first = small("a")
    first.append("changed")
    print(small("a"), small("b", 2), small("a") is first, small("c"), small("b", 2), small("a"))
    nothing()
    nothing()
    for value in (1, 1.0, True, "1", (1, 2), (1.0, 2), None):
        loose(value)
    try:
        loose([1])
    except TypeError as error:
        print(error)
    print(never(1), never(1))
    for n in (1, 1, 2, 2):
        try:
            print(fails(n))
        except ValueError as error:
            print(error)
    box, other = Box(3), Box(2)
    box.parts.append(9)
    print(box.parts, other.parts, box.parts is box.parts, Box.made)
    print(box.scaled(2), box.scaled(2), other.scaled(2))
    Box.shared(1)["m"] = 2
    print(Box.shared(1))

    @lru_cache(maxsize=None)
    def inner(a: int, b: int) -> int:
        print("inner", a, b)
        return a + b + box.size

    print(inner(1, 2), inner(1, 2), inner(2, 1))

    kind = Kind.FILE
    print(kind == "file", "file" == kind, kind != "file", kind == Kind.FILE, kind == Kind.FOLDER, kind in ("file", "x"), kind in ["folder"], kind in {"file"})
    sizes = {"file": 1, "folder": 2}
    print(sizes.get(kind), sizes[kind], kind in sizes, {Kind.FILE: 1}.get(Kind.FILE), hash(kind) == hash("file"))
    print(kind, repr(kind), f"{kind}", f"{kind:>12}|", kind.value, kind.name, kind.title, len(kind), kind.upper(), kind.startswith("f"), kind[0], kind + "s", kind is Kind.FILE)
    print(json.dumps({"kind": kind, "level": Level.HIGH, "all": list(Kind)}), json.dumps({Kind.FOLDER: 1}))
    print(Kind.FILE < Kind.FOLDER, Kind.FILE < "g", sorted([Kind.FOLDER, Kind.FILE]), describe(kind), describe(Kind.FOLDER))
    level = Level.LOW
    print(level == 1, level < 3, level + 1, level in (1, 2), level < Level.HIGH, max(Level), level == 1.0, level != 2, int(level), {1: "one"}.get(level))
    print(level, repr(level), f"{level:03d}", "%d %s" % (level, level), Level(5), Kind("folder"))
    things: list[Any] = ["file", 1, kind, level]
    print(things[0] == things[2], things[1] == things[3], things[2] == things[3], things.index(kind), things.count(1), things[3] + 1, things[2] + "!")
    if kind == "file" and level >= 1:
        print("both")


main()
