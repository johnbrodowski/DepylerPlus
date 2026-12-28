"""`struct` formats that are only known while running."""
import struct

SCALARS = {0: "B", 1: "b", 4: "I", 6: "f", 7: "?", 10: "Q", 11: "q", 12: "d"}


class Data:
    def __init__(self, raw):
        self.raw, self.at = raw, 0

    def num(self, fmt):
        size = struct.calcsize(fmt)
        value = struct.unpack("<" + fmt, self.raw[self.at:self.at + size])[0]
        self.at += size
        return value

    def count(self):
        n = self.num("Q")
        if n > 1000:
            raise ValueError("implausible count")
        return n


def pack_numbers(numbers, kind, order="<"):
    return struct.pack(f"{order}{len(numbers)}{kind}", *numbers)


def attempt(action):
    try:
        print(action())
    except struct.error as e:
        print("struct.error:", e)
    except (ValueError, TypeError) as e:
        print(type(e).__name__, e)


def main():
    dims = [3, 5, 7]
    head = bytearray(b"HEAD")
    head += struct.pack("<I", len(dims))
    head += struct.pack(f"<{len(dims)}QIQ", *dims, 9, 1 << 40)
    head += bytes(-len(head) % 16)
    print(len(head), bytes(head[:8]) if False else bytes(head)[:8])
    d = Data(bytes(head)[4:])
    n = d.num("I")
    got = [d.count() for _ in range(n)]
    print(n, got, sum(got), d.num("I"), d.num("Q") >> 38, d.at)

    for code, kind in SCALARS.items():
        raw = pack_numbers([1, 0, 1], kind)
        values = struct.unpack("<3" + kind, raw)
        print(code, kind, struct.calcsize("<" + kind), raw.hex(), values, len(values), values[0] == 1)

    for order in "<>":
        a, b = struct.unpack(order + "HH", b"\x01\x02\x03\x04")
        print(order, a, b, a + b, struct.unpack_from(order + "I", b"..\x00\x00\x01\x00", 2)[0])

    total = 0
    for kind, value in struct.iter_unpack("<" + "BH", b"\x01\x02\x00\x03\x04\x00"):
        total += kind * value
    print(total)

    print(struct.unpack_from("<IQ", bytearray(struct.pack("<IQ", 7, 8))))
    print(struct.pack("<2I", *[1, 2]) == pack_numbers([1, 2], "I"))
    attempt(lambda: pack_numbers([1, 2], "z"))
    attempt(lambda: pack_numbers([-1], "I"))
    attempt(lambda: struct.pack(f"<{3}I", 1, 2))
    attempt(lambda: struct.unpack("<" + SCALARS[4], b"abc"))
    attempt(lambda: struct.unpack_from("<" + SCALARS[10], b"abcdefghij", 4))
    attempt(lambda: Data(struct.pack("<Q", 5000)).count())
    print(bytes([True, False, True]), bytes([b != 0 for b in b"\x00\x05"]))


main()
