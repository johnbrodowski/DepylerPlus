"""The less usual sides of functions that remember, and of enums of texts and numbers."""
import functools
import json
import math
from collections.abc import Callable
from dataclasses import dataclass
from enum import Enum, IntEnum
from functools import cache, lru_cache
from functools import cached_property as lazy
from functools import lru_cache as memo
from typing import Any, Optional


@cache
def letters(found: frozenset[str]) -> int:
    print("letters", sorted(found))
    return len(found)


@cache
def options(name: str, **more: int) -> str:
    print("options", name, sorted(more))
    return name + str(sum(more.values()))


@cache
def is_nan(x: float) -> bool:
    print("is_nan", x)
    return math.isnan(x)


class Name:
    def __init__(self, text: str) -> None:
        self.text = text

    def __eq__(self, other: object) -> bool:
        return isinstance(other, Name) and fold(self.text) == fold(other.text)

    def __hash__(self) -> int:
        return 5


@cache
def fold(x: Any) -> str:
    return "name " + x.text if isinstance(x, Name) else str(x).lower()


@dataclass
class Loose:
    x: int


@cache
def loose(p: Loose) -> int:
    return p.x


def logged(fn: Callable[[int], int]) -> Callable[[int], int]:
    @functools.wraps(fn)
    def wrapper(n: int) -> int:
        print("log", n)
        return fn(n)

    return wrapper


@cache
@logged
def cache_outside(n: int) -> int:
    return n


@logged
@cache
def cache_inside(n: int) -> int:
    return n


@dataclass(frozen=True)
class Frozen:
    a: int

    @property
    @lru_cache(maxsize=None)
    def huge(self) -> int:
        print("huge", self.a)
        return self.a * 1000000


class Box:
    def __init__(self, n: int) -> None:
        self.n = n

    @lazy
    def size(self) -> int:
        print("size")
        return self.n

    @lazy
    def note(self) -> Optional[str]:
        print("note")
        return None


class Wide(Box):
    @lazy
    def size(self) -> int:
        return super().size * 10


def caches() -> None:
    print(letters(frozenset({"a", "b"})), letters(frozenset({"b", "a"})))
    print(options("a"), options("a"), options("a", x=1), options("a", x=1), options("a", x=2))
    nan = float("nan")
    print(is_nan(nan), is_nan(nan), fold(Name("Ab")), fold(Name("aB")))
    try:
        loose(Loose(1))
    except TypeError as error:
        print(error)
    keys: dict[Loose, int] = {}
    try:
        keys[Loose(1)] = 2
    except TypeError as error:
        print("as a key:", error)
    print(cache_outside(1), cache_outside(1), cache_inside(2), cache_inside(2))
    print(Frozen(2).huge, Frozen(2).huge)

    @memo(maxsize=None)
    def inner(n: int) -> int:
        print("inner", n)
        return n + 1

    print(inner(3), inner(3))
    box = Box(1)
    print(box.size, box.size, box.note, box.note)
    box.n = 7
    del box.size
    print(box.size)
    box.size = 5
    print(box.size, Wide(2).size)
    try:
        del Box(1).size
    except AttributeError as error:
        print(type(error).__name__)
    print(sum(Box(i).n for i in range(3)))


class Kind(str, Enum):
    FILE = "file"
    FOLDER = "folder"
    DIRECTORY = "folder"
    NOTHING = ""

    def shout(self) -> str:
        return self.value.upper() + "!"


class Plain(Enum):
    ONE = 1
    TWO = "two"


class Shown(str, Enum):
    A = "a"
    __str__ = str.__str__


class Level(IntEnum):
    ZERO = 0
    LOW = 1
    HIGH = 2


@dataclass
class Entry:
    tag: str = Kind.FILE
    level: int = Level.LOW


def upper(text: str) -> str:
    return text.upper() + text[0] + text[1:3] + str(len(text)) + f"[{text:>10}]" + str("i" in text) + "-".join(text)


def count(n: int) -> list[int]:
    return list(range(n))


def kind_of(value: Any) -> str:
    if isinstance(value, str):
        return "str " + value
    if isinstance(value, int):
        return "int " + str(value + 1)
    return "?"


def back(kind: Kind) -> str:
    return kind


def enums() -> None:
    print("%s" % Kind.FILE, "%r" % Kind.FILE, "%-12s|" % Kind.FILE, "%s" % Level.LOW, "%r" % Level.LOW, "%d" % Level.HIGH)
    print([bool(k) for k in Kind], [n for n in Level if n], Level.ZERO or 9, Kind.NOTHING or "d", any([Level.ZERO]), not Kind.NOTHING)
    print(kind_of(Kind.FILE), kind_of(Level.HIGH), kind_of("q"), isinstance(Kind.FILE, str))
    print(upper("file"), upper(Kind.FILE), count(2), count(Level.HIGH), back(Kind.FILE), [Kind.FILE, "x"])
    print(Entry(), Entry().tag.upper(), Entry().level + 1, Entry("t", 4))
    print("{:03d} {:>10}|".format(Level.HIGH, Kind.FILE), abs(Level.HIGH), -Level.HIGH, ~Level.LOW, sum([Level.LOW, Level.HIGH]))
    print(hash(Level.HIGH), hash(Level.HIGH) == hash(2), Kind.DIRECTORY.name, list(Kind), Kind["DIRECTORY"], Kind.DIRECTORY is Kind.FOLDER, len(Kind))
    print(round(Level.HIGH), sorted({"b": 2, Kind.FILE: 1, "a": 3}.items()))
    print(Shown.A, f"{Shown.A}", repr(Shown.A), {"file", "z"} & {Kind.FILE})
    print(",".join([Kind.FILE, Kind.FOLDER]), ",".join(k for k in Kind), Kind.FILE in "my file", Kind.FILE in Kind)
    held: list[Any] = [1, "two", "ONE", Plain.ONE, Kind.FILE, "file", None]
    print("file" in Kind, "FILE" in Kind, 2 in Level, 5 in Level, "FILE" in Kind.__members__, "file" in Kind.__members__, list(Kind.__members__))
    print([x in Plain for x in held], [x in Kind for x in held], Plain.ONE in Plain, Plain.ONE == 1)
    print(["a", "b", "c"][Level.LOW], "abc"[: Level.HIGH], list(range(Level.HIGH)), "my file".endswith(Kind.FILE), "file x".replace(Kind.FILE, "f"))
    names: list[str] = []
    names.append(Kind.FILE)
    names.append("b")
    text = "a "
    text += Kind.FILE
    print(names, text, Kind.FILE.shout(), json.dumps(names))
    for left, right in ((Kind.FILE, 3), (Level.LOW, "a")):
        try:
            print(left < right)
        except TypeError as error:
            print(error)
    try:
        print(Kind.FILE < 3)
    except TypeError as error:
        print(error)


caches()
enums()
