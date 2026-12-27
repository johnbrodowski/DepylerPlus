import re


def poke(d, part, num):
    print(d, len(d), bool(d), d[0], d[-1], d[1:3], d[::-1])
    print(d.split(), d.split(part, 1), d.rsplit(part, maxsplit=1), d.split(maxsplit=1))
    print(d.strip(), d.lstrip(), d.rstrip(part), d.upper(), d.title(), d.swapcase())
    print(d.find(part), d.rfind(part), d.count(part), d.index(part), d.find(num))
    print(d.startswith((part, b"a")), d.endswith(part, 0, 3), part in d, num not in d)
    print(d.replace(part, b"+", 1), d.partition(part), d.removeprefix(part), d.zfill(12))
    print(d.splitlines(keepends=True), d.hex(sep=" "), d.center(20, b"*"))
    print(repr(d.decode()), repr(d.decode(errors="replace")), repr(str(d, "utf-8")), str(d), f"{d!r}")
    print(d + part, d * 2, d == part, d < part, d == "x", part.join(d.split()), bytes(d))
    print(sum(d), list(d)[:4], {d: 1}[d], len({d, part, d}))


def words(w, how):
    print(w.encode(), w.encode(how, "replace"), w.encode(errors="ignore", encoding=how))
    try:
        print(w.encode(how))
    except UnicodeEncodeError as e:
        print(e)
        print(repr(e), e.start, e.end, e.reason)


def decode(data, how):
    try:
        print(data.decode(how))
    except UnicodeDecodeError as e:
        print(e)
        print(repr(e), e.start, e.end, e.reason)


def made(x):
    try:
        print(bytes(x), int(x) if isinstance(x, bytes) else 0)
    except TypeError as e:
        print("TypeError", e)
    except ValueError as e:
        print("ValueError", e)


def add(a, b):
    try:
        print(a + b)
    except TypeError as e:
        print("TypeError", e)


def main() -> None:
    values: list = [b"  one, two, three, \r\n", 1, "s"]
    poke(values[0], b" ", 32)
    poke(b"abc abc", b"b", 99)
    words("héllo €😀", "latin-1")
    words(values[2], "ascii")
    for data in [b"Ol\xe9", b"ab\xe2\x82", b"\xc3(", b"ok"]:
        decode(data, "utf-8")
        print(data.decode("utf-8", "replace"), data.decode("latin-1"))
    decode(b"a\xffb", "ascii")
    for value in [b"12", 3, [65, 66], "no", -1, [300], 1.5, b"xy"]:
        made(value)
    add(b"a", b"b")
    add(b"a", "b")
    add("a", b"b")
    add(values[1], b"b")
    sep = re.compile(rb"[,;]\s*")
    print(sep.split(values[0]), re.split(b"[,;]", b"a;b,c", maxsplit=1), sep.findall(b"a; b, c"))
    print(re.split(rb"(\W+)", b"caf\xc3\xa9 ok"), re.findall(rb"(?:x)\w", b"XA xb", re.I))
    print(bytes(range(256)))
    print(bytes.fromhex("de ad BE EF"), b"x y".hex(), bytes(), bytes(3))


main()
