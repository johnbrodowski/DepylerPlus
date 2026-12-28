"""Pieces of binary data: bytearrays where bytes go, small floats, counted text."""
import base64
import struct
import sys
import threading
import os
from typing import Optional


class Header:
    LAYOUT = "<2sIHH"
    SIZE = struct.calcsize(LAYOUT)
    HALF = SIZE // 2


class Buffer:
    def __init__(self):
        self.extra: Optional[bytearray] = None

    def grow(self, data):
        if self.extra is None:
            self.extra = bytearray()
        self.extra += data


def take(raw, n):
    if len(raw) < n:
        return None
    return bytearray(raw[:n])


def numbers(raw, kind, order="<"):
    n = len(raw) // struct.calcsize(order + kind)
    return struct.unpack(f"{order}{n}{kind}", raw)


def attempt(action):
    try:
        print(action())
    except struct.error as e:
        print("struct.error:", e)
    except (ValueError, TypeError, OverflowError) as e:
        print(type(e).__name__, e)


def small_floats():
    values = [0.0, -0.0, 1.0, -2.5, 65504.0, 0.1, 1e-7, 6.1e-5, 3e-8, float("inf"), 2049.0, 2051.0]
    raw = struct.pack(f"<{len(values)}e", *values)
    print(raw.hex(), numbers(raw, "e"))
    print(struct.unpack(">2e", b"\x3c\x00\xc0\x00"), struct.pack(">e", 1.5), numbers(b"\x00\x7e", "e"))
    attempt(lambda: struct.pack("<e", 65520.0))
    attempt(lambda: struct.pack("<" + "e", 65519.9))


def counted():
    raw = struct.pack("<5pB", b"abcdefg", 7)
    print(raw, struct.unpack("<5pB", raw), struct.calcsize("<" + "4p"), struct.pack("3p", b"a"))
    print(struct.calcsize("P") == struct.calcsize("N"))


def arrays():
    b = bytearray(b"b")
    print(b"abcb".find(b), b in b"abc", b"abcb".count(b), b"abc".index(b), b"abc".startswith(b), b"cab".endswith(b))
    pieces = [bytearray(b"x"), bytearray(b"yz")]
    print(b"-".join(pieces), struct.pack("<3s", b), str(b, "utf-8"), base64.b64encode(b))
    head = take(b"\x05\x00\x00", 2)
    print(struct.unpack("<H", head)[0], struct.unpack("<" + "H", head)[0], take(b"", 1))
    buffer = Buffer()
    buffer.grow(b"xy")
    buffer.grow(b"z")
    print(buffer.extra)


def worked_out():
    n = struct.unpack("<" + "H", b"\x07\x00")[0]
    print(~n, -n, n ^ 1)
    attempt(lambda: ~struct.unpack("<" + "f", bytes(4))[0])
    try:
        a, b, c, *d = [1, 2]
        print(a, b, c, d)
    except ValueError as e:
        print(e)


def file_numbers():
    with open("p63a.bin", "wb") as f:
        f.write(b"abc" * 10)
    with open("p63b.bin", "wb") as f:
        f.write(b"abc")
    first, second = open("p63a.bin", "rb"), open("p63b.bin", "rb")
    number = first.fileno()
    found = []

    def work():
        found.append(second.fileno() == number)
        found.append(os.fstat(second.fileno()).st_size)
        found.append(os.fstat(number).st_size)

    t = threading.Thread(target=work)
    t.start()
    t.join()
    print(found)
    first.close()
    second.close()
    os.remove("p63a.bin")
    os.remove("p63b.bin")


def main():
    small_floats()
    counted()
    arrays()
    worked_out()
    file_numbers()
    print(sys.platform.startswith("win") == (os.name == "nt"), sys.platform.lower() == sys.platform)
    print(Header.LAYOUT, Header.SIZE, Header.HALF)


main()
