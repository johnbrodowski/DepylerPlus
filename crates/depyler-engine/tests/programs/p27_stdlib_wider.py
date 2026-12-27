import base64
import binascii
import bisect
import functools
import logging
import struct
import sys
import textwrap
import warnings
from contextlib import suppress
from dataclasses import dataclass
from functools import partial, total_ordering
from logging import getLogger


def codes() -> None:
    for data in [b"", b"f", b"fo", b"foo", b"foob", bytes(range(250, 256))]:
        text = base64.b64encode(data)
        print(text, base64.b64decode(text) == data, base64.urlsafe_b64encode(data))
    print(base64.standard_b64decode("Zm9v"), base64.urlsafe_b64decode(b"-_8="), base64.b64encode(b"\xfb\xff", altchars=b"@$"))
    print(base64.b64decode("Zm 9v\nYg==!!"), base64.b64decode(b"@$8=", b"@$"))
    for bad in ["abc", "a", "Zm9v====x", "Z===", "é"]:
        try:
            print(base64.b64decode(bad))
        except binascii.Error as e:
            print("binascii", e, repr(e))
        except ValueError as e:
            print("value", e)
    try:
        base64.b64decode("Zm 9v", validate=True)
    except ValueError as e:
        print(e)


def structs() -> None:
    data = struct.pack("<bBhHiIqQ", -1, 255, -2, 65535, -3, 4294967295, -4, 5)
    print(data, len(data))
    print(struct.unpack("<bBhHiIqQ", data))
    print(struct.pack("bhi?dq0l", 1, 2, 3, True, 1.5, -1), struct.calcsize("bhi?dq0l"), struct.calcsize("!bhi"))
    print(struct.pack("@3s0s2xc?", b"abcdef", b"z", b"q", []))
    print(struct.unpack(">3sx?fd", struct.pack(">3sx?fd", b"ab", 1, 1.5, -2)))
    print(struct.unpack_from(">HH", b"\x00\x01\x00\x02\x00\x03", 2), struct.unpack_from(">H", b"\x00\x07\x00\x09", -2))
    nine = struct.unpack("9B", bytes(range(9)))
    print(nine, sum(nine))
    values = [1, 2, 3]
    print(struct.pack(">3H", *values), struct.pack(">H2B", 9, *values[:2]))
    for value in [256, -1]:
        try:
            struct.pack("B", value)
        except struct.error as e:
            print(e)
    try:
        struct.pack("b", -129)
    except struct.error as e:
        print(e)
    try:
        struct.pack("i", 2147483648)
    except struct.error as e:
        print(e)
    try:
        struct.pack(">h", 70000)
    except struct.error as e:
        print(e)
    try:
        struct.pack("B", 1, 2)
    except Exception as e:
        print(e)
    try:
        struct.unpack(">I", b"ab")
    except struct.error as e:
        print(e)
    try:
        struct.pack(">f", 1e39)
    except OverflowError as e:
        print(e)


@dataclass
class Point:
    x: int
    y: int


@total_ordering
class Version:
    def __init__(self, major: int, minor: int):
        self.major = major
        self.minor = minor

    def __eq__(self, other):
        return (self.major, self.minor) == (other.major, other.minor)

    def __gt__(self, other):
        return (self.major, self.minor) > (other.major, other.minor)

    def __repr__(self):
        return f"v{self.major}.{self.minor}"


def searching() -> None:
    scores = [60, 70, 80, 90]
    print([bisect.bisect(scores, s) for s in [0, 60, 65, 90, 100]])
    print(bisect.bisect(scores, 70.0), bisect.bisect_left(scores, 70.5), bisect.bisect_right(scores, 75, 2), bisect.bisect_left(scores, 90, 0, 2))
    words = ["apple", "kiwi", "banana_split"]
    print(bisect.bisect_left(words, 4, key=len), bisect.bisect_right(words, 5, key=len))
    bisect.insort(words, "fig", key=len)
    print(words)
    pairs = [(1, "b"), (3, "a")]
    bisect.insort(pairs, (2, "z"))
    bisect.insort_right(pairs, (1, "a"))
    print(pairs, bisect.bisect_left((1, 2, 3), 2))
    versions = []
    for major, minor in [(2, 0), (1, 5), (1, 0), (3, 1)]:
        bisect.insort(versions, Version(major, minor))
    print(versions)
    print(versions[0] < versions[1], versions[0] <= versions[0], versions[2] >= versions[1], versions[3] > versions[0])
    print(sorted(versions, reverse=True), min(versions), max(versions))
    try:
        bisect.bisect(scores, 1, -1)
    except ValueError as e:
        print(e)


def add(a: int, b: int = 10, c: int = 100) -> int:
    return a + b + c


class Greeter:
    def __init__(self, greeting: str):
        self.greeting = greeting

    def greet(self, name: str, mark: str = "!") -> str:
        return f"{self.greeting} {name}{mark}"


def noisy(x: int) -> int:
    print("worked out", x)
    return x


def partials() -> None:
    both = partial(add, noisy(1))
    print("made")
    print(both(), both())
    later = functools.partial(add, c=noisy(2))
    print(later(1), later(5))
    print(list(map(partial(add, noisy(3)), [1, 2, 3])))
    print(list(filter(partial(Greeter("x").greet, mark=""), ["a", "b"])))
    hello = partial(Greeter("Hi").greet, mark="?")
    print(hello("Bo"), sorted([3, 1, 2], key=partial(add, b=0)))
    make = partial(Greeter)
    print(make("Yo").greet("Al"))
    parse = partial(int, base=2)
    print(parse("101"))
    for f in [partial(add, 1, 2), partial(add, 3, 4)]:
        print(f())


class Oops(KeyError):
    pass


def swallowing() -> int:
    table = {}
    total = 0
    with suppress(LookupError):
        total += table["missing"]
        total += 100
    with suppress(ValueError, Oops):
        raise Oops("x")
    for item in ["1", "two", "3"]:
        with suppress(ValueError):
            total += int(item)
    with suppress():
        total += 1
    try:
        with suppress(KeyError):
            total += int("z")
    except ValueError as e:
        print("passed through", e)
    with suppress(KeyError):
        return table["nope"]
    return total


class Careful(UserWarning):
    pass


def warned() -> None:
    warnings.simplefilter("error")
    for attempt in [1, 2]:
        try:
            warnings.warn("boom")
        except UserWarning as e:
            print("raised", e, repr(e))
    try:
        warnings.warn("old", DeprecationWarning)
    except Warning as e:
        print(repr(e))
    try:
        warnings.warn("hm", Careful)
    except Careful as e:
        print("careful", e)
    warnings.filterwarnings("ignore", category=Careful)
    warnings.warn("hm", Careful)
    warnings.warn(Careful("quiet"))
    try:
        warnings.warn(RuntimeWarning("fast"), stacklevel=3)
    except RuntimeWarning as e:
        print(e)
    warnings.resetwarnings()


class Loud:
    def __str__(self):
        print("formatting")
        return "loud"

    def __repr__(self):
        return "Loud()"


def layout() -> None:
    text = "    one\n      two\n\n    three\n\t\n"
    print(repr(textwrap.dedent(text)))
    print(repr(textwrap.dedent("  a\n\tb")), repr(textwrap.dedent("\t x\n\t y")))


class Service:
    def __init__(self, name: str):
        self.log = getLogger("app." + name)

    def work(self, n: int) -> None:
        self.log.debug("step %d", n)
        self.log.info("done %(n)03d %(who)s", {"n": n, "who": self.log.name})


def logged() -> None:
    logging.basicConfig(format="%(levelname)-8s|%(levelno)d|%(name)s|%(message)s", stream=sys.stdout, level="INFO")
    logging.basicConfig(level=logging.DEBUG, format="%(message)s")
    root = logging.getLogger()
    app = getLogger("app")
    service = Service("db")
    service.work(1)
    app.setLevel(logging.DEBUG)
    service.work(2)
    print(service.log.getEffectiveLevel(), service.log.isEnabledFor(10), root.isEnabledFor(10), root.name)
    print(getLogger("app") is app, app.level, service.log.level)
    logging.debug("root hidden %s", Loud())
    logging.info("root shown %s %r", Loud(), Loud())
    logging.warning("%5.2f|%-4d|%+x|%#o|%c%c|%%|%10s|%.2s|%a", 3.14159, 7, 255, 8, 65, "b", True, "abcdef", "é")
    logging.error("lists %s %r %s", [1, 2], {"a": (None, 2.0)}, Point(1, 2))
    logging.critical("nothing to fill %s")
    logging.log(35, "custom %d%%", 50)
    logging.log(logging.ERROR, Loud())
    args = ("x", 2)
    app.info("star %s %d", *args)
    app.fatal("%(a)s", {"a": 1})
    try:
        root.setLevel("LOUD")
    except ValueError as e:
        print(e)
    logging.basicConfig(force=True, stream=sys.stdout, format="%(name)s> %(message)s")
    app.error("after force")


codes()
structs()
searching()
partials()
print(swallowing())
warned()
layout()
logged()
