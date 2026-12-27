import base64
import bisect
import contextlib
import functools
import logging
import struct
import sys
import textwrap
import warnings

logging.basicConfig(stream=sys.stdout, format="%(levelname)s:%(message)s", level=logging.INFO)
log = logging.getLogger(__name__)


@functools.total_ordering
class Handler:
    def __init__(self, priority: int, name: str):
        self.priority = priority
        self.name = name

    def __eq__(self, other):
        return self.priority == other.priority

    def __lt__(self, other):
        return self.priority < other.priority


def send(target: str, text: str, prefix: str = "PRIVMSG") -> str:
    return f"{prefix} {target} :{text}"


def encoding() -> None:
    secret = base64.b64encode(b"\x00alice\x00pw")
    print(secret, secret.decode())
    print(base64.b64decode(secret), base64.b64decode("aGVsbG8="))
    print(base64.b64encode(b""), base64.b64encode(b"ab"))


def packing() -> None:
    packed = struct.pack(">L", 3232235777)
    parts = struct.unpack("BBBB", packed)
    print(packed, parts, ".".join(map(str, parts)))
    print(struct.pack("BBBB", *parts), struct.unpack(">L", packed)[0])
    print(struct.pack("!H", 6667), struct.unpack("!i", b"\xff\xff\xff\xfe"))
    number, small = struct.unpack(">lB", b"\x00\x00\x01\x00\x07")
    print(number + small)


def ordering() -> None:
    numbers = [1, 4, 4, 9]
    print(bisect.bisect_left(numbers, 4), bisect.bisect_right(numbers, 4), bisect.bisect(numbers, 0))
    bisect.insort(numbers, 5)
    bisect.insort_left(numbers, 0)
    print(numbers)
    handlers = []
    for priority, name in [(5, "e"), (1, "a"), (3, "c"), (1, "b")]:
        bisect.insort(handlers, Handler(priority, name))
    print([h.name for h in handlers])
    print(handlers[0] > handlers[-1], handlers[0] <= handlers[1], max(handlers).name)


def partials() -> None:
    greet = functools.partial(send, "#room")
    notice = functools.partial(send, "bob", prefix="NOTICE")
    print(greet("hi"), notice("psst"))
    print(list(map(functools.partial(send, "x"), ["1", "2"])))


def quiet() -> None:
    table = {"a": 1}
    with contextlib.suppress(KeyError):
        print(table["b"])
        print("not reached")
    with contextlib.suppress(ValueError, KeyError):
        int("x")
    print("carried on")
    warnings.filterwarnings("ignore")
    warnings.warn("old way", DeprecationWarning, stacklevel=2)
    print(textwrap.dedent("""
        first
          second
        """).strip())


def logged() -> None:
    log.debug("hidden %s", "detail")
    log.log(logging.DEBUG - 2, "also hidden")
    log.info("joined %s as %s", "#room", "alice")
    log.warning("retry %d of %d", 1, 3)
    log.error("plain")
    log.info("bytes %s and %r", b"ab", "cd")


encoding()
packing()
ordering()
partials()
quiet()
logged()


# ------------------------------------------- found by review ----


@functools.total_ordering
class Version:
    def __init__(self, n):
        self.n = n

    def __lt__(self, other):
        return self.n < other.n


class OnlyGreater:
    def __init__(self, p):
        self.p = p

    def __gt__(self, other):
        print("gt", self.p, other.p)
        return self.p > other.p


class OnlyAtMost:
    def __init__(self, p):
        self.p = p

    def __le__(self, other):
        return self.p <= other.p


class Stepper:
    def go(self, a, b):
        return (a, b)


def reflected() -> None:
    mixed: list = [Version(2), 0]
    other: list = [Version(3), 0]
    print(mixed[0] > Version(1), mixed[0] >= other[0], mixed[0] <= other[0], mixed[0] < other[0])
    heights: list = []
    for p in [3, 1, 2]:
        bisect.insort(heights, OnlyGreater(p))
    print([item.p for item in heights])
    print(OnlyGreater(1) < OnlyGreater(2), OnlyGreater(1) > OnlyGreater(2))
    print([item.p for item in sorted([OnlyGreater(2), OnlyGreater(1)])])
    low: list = [OnlyAtMost(1), 0]
    print(low[0] <= OnlyAtMost(2), low[0] >= OnlyAtMost(2))
    try:
        print(low[0] < OnlyAtMost(2))
    except TypeError as error:
        print(error)
    steps: list = [Stepper(), 1]
    print(steps[0].go(1, 2))
    try:
        print(steps[0].go(1, 2, 3))
    except TypeError:
        print("too many")


def divided(x: int) -> int:
    with contextlib.suppress(ZeroDivisionError):
        return 10 // x


def refused_name(x: int) -> str:
    with contextlib.suppress(ValueError):
        raise ValueError(x)


def halved(x: int) -> int:
    try:
        return 10 // x
    except ZeroDivisionError:
        pass


def fallen() -> None:
    print(divided(0), divided(2), refused_name(1), halved(0), halved(5))


def together(a, b):
    return a, b


def bound_twice() -> None:
    print(functools.partial(together, 1)(2))
    print(functools.partial(together, b"<")(b"a"))


reflected()
fallen()
bound_twice()
