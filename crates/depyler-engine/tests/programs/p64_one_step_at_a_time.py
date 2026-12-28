"""Things that must happen only as far as asked, and names inside a class body."""
import json
import os
import pickle
import struct
from dataclasses import dataclass
from enum import Enum, IntEnum


def attempt(what, action):
    try:
        print(what, "->", action())
    except Exception as e:
        print(what, "->", type(e).__name__, e)


class Counter:
    def __init__(self, n):
        self.n = n
        self.seen = 0

    def __iter__(self):
        while True:
            self.seen += 1
            yield self.n
            self.n += 1


def endless():
    i = 0
    while True:
        i += 1
        yield i


def steps():
    c = Counter(5)
    for x in c:
        print(x, c.seen)
        if x == 7:
            break
    try:
        a, b = endless()
        print(a, b)
    except ValueError as e:
        print(e)
    it = iter([1, 2, 3, 4])
    try:
        a, b = it
        print(a, b)
    except ValueError as e:
        print(e, list(it))
    a, b = map(str, [1, 2])
    print(a, b)

    def bad():
        yield 1
        raise KeyError("inside")

    try:
        a, b = bad()
        print(a, b)
    except KeyError as e:
        print("raised", e)
    n = 0

    def step():
        nonlocal n
        n += 1
        if n > 2:
            raise StopIteration
        return n

    print([x for x in iter(step, 0)])


def followed():
    with open("p64.txt", "w") as w, open("p64.txt") as r:
        for i in range(3):
            w.write("entry %d\n" % i)
            w.flush()
            print(repr(r.readline()), repr(r.readline()))
    with open("p64.txt", "w", newline="") as f:
        f.write("é" * 5000 + "\r\n" + "ab\rcd\n" * 2 + "end\r")
    with open("p64.txt") as f:
        lines = f.readlines()
        print(len(lines), len(lines[0]), lines[1:])
        f.seek(0)
        print(len(f.read(4999)), repr(f.read(3)), repr(f.read(0)), repr(f.read()), repr(f.read(1)))
    with open("p64.txt", newline="") as f:
        print([len(line) for line in f])
    with open("p64.txt", "wb") as f:
        f.write(b"ok\n" * 4000 + b"\xff\n")
    n = 0
    try:
        with open("p64.txt", encoding="utf-8") as f:
            for _ in f:
                n += 1
    except UnicodeDecodeError as e:
        print(n, e)
    with open("p64.txt", encoding="utf-8", errors="replace") as f:
        print(repr(f.read()[-3:]))
    with open("p64.txt", "wb") as f:
        f.write("a\n€".encode()[:-1])
    with open("p64.txt", encoding="utf-8") as f:
        attempt("cut off", lambda: f.read())


def modes():
    for how in ["w+b", "r+b", "bw", "rb"]:
        kinds = {"w+b": lambda: open("p64.bin", "w+b"), "r+b": lambda: open("p64.bin", "r+b"),
                 "bw": lambda: open("p64.bin", "bw"), "rb": lambda: open("p64.bin", "rb")}
        with kinds[how]() as f:
            print(how, f.mode)
    with open("p64.bin", "a+b") as f:
        print(f.mode)
    for m in ["q", "", "r", "rw", "rr", "+"]:
        attempt(repr(m), lambda: open("p64.txt", m).close())
    f = open("p64.bin", "rb")
    try:
        f.write(b"x")
    except OSError as e:
        print(e)
    f.close()
    attempt("next", lambda: next(f))
    attempt("list", lambda: list(f))


def damaged():
    for data in [b"", b"\x80\x04", b"\x80\x04K", b"\x80\x04K\x01", b"\x80\x09.", b"\xff", b"zz"]:
        with open("p64.pkl", "wb") as f:
            f.write(data)
        with open("p64.pkl", "rb") as f:
            attempt(data, lambda: pickle.load(f))
    os.remove("p64.pkl")
    try:
        json.loads('{"a": 1,\n "b": }')
    except json.JSONDecodeError as e:
        print(e.lineno, e.colno, e.pos, e.msg)
    attempt("mark", lambda: json.loads("\ufeff{}"))


def pairs():
    with open("p64.txt", "w") as f:
        f.write("a,b\nc,d\n")
    things = {"f": open("p64.txt"), "n": 1}
    f = things["f"]
    print(dict(line.strip().split(",") for line in f))
    attempt("one number", lambda: unpack_two(json.loads("[null, 3]")[0]))
    attempt("three", lambda: unpack_two([1, 2, 3]))


def unpack_two(v):
    a, b = v
    return a, b


def kind(v):
    return isinstance(v, OSError), isinstance(v, IOError), isinstance(v, (KeyError, ValueError)), isinstance(v, Exception), type(v).__name__


class Loud(IOError):
    pass


def kinds():
    print(kind(1))
    for action in [lambda: open("nope.txt"), lambda: int("x")]:
        try:
            action()
        except Exception as e:
            print(kind(e))
    try:
        raise IOError("boom")
    except OSError as e:
        print(e, type(e).__name__, issubclass(Loud, IOError))
    try:
        raise Loud("mine")
    except EnvironmentError as e:
        print(e)


class Signed:
    def __invert__(self):
        return 7

    def __neg__(self):
        return -8

    def __pos__(self):
        return 9


def signs(v):
    out = []
    for action in [lambda: ~v, lambda: -v, lambda: +v]:
        try:
            out.append(action())
        except TypeError as e:
            out.append(str(e))
    return out


SIZE = 100
name = "module"


class Shape:
    SIZE = 4
    SIZE = SIZE + 1
    name = "shape"
    RANGE = [i for i in range(SIZE)]
    PAIRS = {k: v for k, v in zip("ab", RANGE)}
    pick = max(["bb", "a"], key=lambda name: len(name))

    def get(self, n=SIZE, *, half=SIZE // 2):
        return n, half


@dataclass
class Record:
    COUNT = 3
    a: int = COUNT
    b: int = COUNT * 2 + SIZE


class Num(IntEnum):
    LOW = 1
    HIGH = LOW << 4
    BOTH = LOW | HIGH


class Word(Enum):
    ONE = "one"
    TWO = ONE + "two"


def main():
    steps()
    followed()
    modes()
    damaged()
    pairs()
    kinds()
    print(signs(1), signs(True), signs(2.5), signs("s"), signs(Signed()), +(SIZE == 100))
    print(Shape.SIZE, Shape.RANGE, Shape.PAIRS, Shape.pick, Shape().get(), Shape().get(1), Record(), name)
    print(Num.HIGH.value, Num.BOTH.value, Word.TWO.value)
    print(2.0 ** -25, 9 * 2.0 ** -23, 5 * 2.0 ** -23, 0.1, 1e22, 123456789.123456789, 5e-324, 2.0 ** 60, 1 / 3)
    print(bytearray(b"it's"), bytearray(b"\"'"), struct.pack("P", -1))
    os.remove("p64.bin")


main()
