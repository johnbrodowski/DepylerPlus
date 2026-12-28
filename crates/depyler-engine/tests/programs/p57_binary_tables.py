import struct


class Bad(Exception):
    pass


def records(blob, words):
    return list(struct.iter_unpack("<%dQ" % words, blob))


def fields():
    blob = struct.pack("<6Q", 1, 2, 3, 4, 5, 6)
    for a, b, c in records(blob, 3):
        print(a + b + c)
    pairs = records(blob, 2)
    print(len(pairs), pairs[1][0], pairs[0][:2], pairs)
    print([w for (w,) in records(blob, 1)])
    for kind, value in struct.iter_unpack("<BH", struct.pack("<BHBH", 1, 500, 2, 600)):
        print(kind, value)
    print(struct.unpack("<%dh" % 3, struct.pack("<3h", -1, 0, 7)))
    print(struct.unpack_from("<%dI" % 2, blob, 8))
    print(list(struct.iter_unpack("<d", struct.pack("<2d", 1.5, -2.0))))
    for bad in [b"123", b"123456789"]:
        try:
            records(bad, 1)
        except struct.error as e:
            print("struct:", e)


def build():
    out = bytearray(b"HDR1")
    other = out
    out += struct.pack("<II", 7, 0)
    out += b"".join([b"ab", b"cd"])
    print(len(out), len(other), bytes(out))
    out[8:12] = struct.pack("<I", len(out))
    print(bytes(other))
    out[0:2] = b"XYZ"
    out[-2:] = b""
    print(len(out), bytes(out))
    out.append(65)
    out.extend(b"BC")
    out[0] = 120
    print(out[0], out[-1], bytes(out))
    empty = bytearray()
    print(len(empty), bool(empty), bool(out), bytes(empty))
    print(len(bytearray(3)), bytes(bytearray(3)))
    copy = bytearray(out)
    copy += b"!"
    print(len(copy) - len(out), copy == out, out == bytearray(bytes(out)))
    for wrong in [256, -1]:
        try:
            out.append(wrong)
        except ValueError as e:
            print("ValueError:", e)
    try:
        out[100] = 1
    except IndexError as e:
        print("IndexError:", e)
    print(out == bytes(out), b"zz" < out, out != copy, out is copy, out < copy)
    print(out, repr(empty), len([out, copy]))
    return bytes(out)


def need(ok, why):
    if not ok:
        raise Bad(why)


if __name__ == "__main__":
    fields()
    table = build()
    print(len(table))
    try:
        need(len(table) < 5, "too large: %d" % len(table))
    except (Bad, OSError, struct.error) as e:
        print("refused: %s" % e)
