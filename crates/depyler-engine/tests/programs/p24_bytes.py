import re


class LineBuffer:
    """Collects raw bytes and hands back whole lines, as a network client does."""

    separator = re.compile(b"\r?\n")

    def __init__(self):
        self.buffer = b""

    def feed(self, data):
        self.buffer += data

    def lines(self):
        lines = self.separator.split(self.buffer)
        self.buffer = lines.pop()
        return lines

    def __len__(self):
        return len(self.buffer)


def literals() -> None:
    print(b"hi\r\n")
    print(b"\x00\x1f\x7f\xff\t\\")
    print(b"it's", b'say "x"', b"both ' \"")
    print([b"a", b""], (b"b",))
    print(len(b""), len(b"abc"), bool(b""), bool(b"\x00"))


def coding() -> None:
    word = "héllo"
    packed = word.encode("utf-8")
    print(packed, len(word), len(packed))
    print(word.encode(), word.encode("latin-1"))
    print(packed.decode("utf-8"), packed.decode(), packed.decode("latin-1"))
    print(b"Ol\xe9".decode("utf-8", "replace"), b"Ol\xe9".decode("latin-1"))
    print("ab".encode("ascii"))
    for raw in [b"ok", b"Ol\xe9"]:
        try:
            print(raw.decode("utf-8", "strict"))
        except UnicodeDecodeError:
            print("not utf-8:", raw)


def pieces() -> None:
    data = b"PRIVMSG #room :hello there\r\n"
    print(data[0], data[-1], data[:7], data[8:13], data[::-1])
    print(sum(data), max(data), list(data[:3]))
    print(b"room" in data, b"roof" in data, 35 in data, 36 not in data)
    print(data + b"x", b"ab" * 3, data == data, b"a" < b"b", sorted([b"b", b"a", b"ab"]))
    count = 0
    for byte in b"abc":
        count += byte
    print(count)


def methods() -> None:
    data = b"  one two,three \r\n"
    print(data.strip(), data.rstrip(), data.rstrip(b"\r\n"), data.lstrip())
    print(data.split(), data.split(b" "), data.split(b",", 1))
    print(data.find(b"two"), data.find(b"six"), data.count(b" "), data.index(b"o"))
    print(data.startswith(b"  one"), data.endswith(b"\n"))
    print(data.replace(b"one", b"1"), data.upper(), b"ABC".lower())
    print(data.partition(b","), b", ".join([b"x", b"y", b"z"]))


def buffered() -> None:
    buffer = LineBuffer()
    buffer.feed(b"foo\nbar")
    print(len(buffer), buffer.lines(), len(buffer))
    buffer.feed(b"bar\r\nbaz\n")
    for line in buffer.lines():
        print(line.decode("utf-8"), end=";")
    print(len(buffer))
    seen: dict = {}
    seen[b"key"] = 1
    print(b"key" in seen, seen[b"key"], f"{b'x y'}|{b'z'!r}")


literals()
coding()
pieces()
methods()
buffered()


# ------------------------------------------- found by review ----


def odd_text(text) -> None:
    print(text.split(" ", 1), text.split(maxsplit=1), text.rsplit(" ", 1))
    print(text.find("a", 1), text.rfind("a", 0, 2), text.index("a", 1), text.rindex("a", 0, 2))
    print(text.find("", 9), text.count("a", 1), text.count("", 2, 4))
    print(text.replace("a", "_", 1), text.splitlines(True), text.splitlines(keepends=True))
    print(text.startswith("b", 1), text.startswith(("x", "a"), 1), text.endswith("a", 0, 2))
    print(text.partition(" "), text.rpartition(" "), text.casefold(), text.expandtabs(tabsize=2))
    print(text.upper(), text.isidentifier(), text.removeprefix("a"), text.center(9, "*"))


def odd_text_known() -> None:
    text = "aa a\n\tq"
    print(text.split(" ", 1), text.split(maxsplit=1), text.rsplit(" ", 1))
    print(text.find("a", 1), text.rfind("a", 0, 2), text.index("a", 1), text.rindex("a", 0, 2))
    print(text.find("", 9), text.count("a", 1), text.count("", 2, 4))
    print(text.replace("a", "_", 1), text.splitlines(True), text.splitlines(keepends=True))
    print(text.startswith("b", 1), text.startswith(("x", "a"), 1), text.endswith("a", 0, 2))
    print(text.partition(" "), text.rpartition(" "), text.casefold(), text.expandtabs(tabsize=2))
    breaks = "a\x0bb\x0cc\x1cd\x1de\x1ef\x85g\u2028h\u2029i\r\nj\rk"
    print(breaks.splitlines(), breaks.splitlines(True))


def odd_lists(values) -> None:
    values.sort(reverse=True)
    print(values, values.index(3, 1), values.index(1, -1), values.count(3))


def odd_lists_known() -> None:
    numbers = [3, 1, 3, 2]
    print(numbers.index(3, 1), numbers.index(2, 1, 4), numbers.count(3))
    print((3, 1, 3).index(3, 1), (3, 1, 3).count(3))


def binary_files() -> None:
    with open("bin.tmp", "w", encoding="utf-8") as f:
        f.write("é\nsecond\n")
    with open("bin.tmp", "rb") as f:
        data = f.read()
    print(len(data) > 8, data.replace(b"\r\n", b"\n"), data.decode("utf-8").splitlines())
    with open("bin.tmp", "wb") as out:
        print(out.write(b"\x00\xffone\ntwo\n"))
        out.writelines([b"three\n", b"four"])
    with open("bin.tmp", "rb") as f:
        print(f.read(2), f.readline(), f.readlines())
    with open("bin.tmp", "rb") as f:
        for row in f:
            print(row, end=" ")
    print()


def escapes() -> None:
    print(re.split(rb"\000", b"a\x00b"), re.split(rb"\101", b"aAb"), re.split(rb"\07", b"a\x07b"))
    print(re.split(r"\000", "a\x00b"), re.split(r"\101", "aAb"), re.split(r"[\101-\103]", "xByCz"))
    print(re.findall(r"(?i)a", "aA"), re.findall(r"(?m)^a", "a\nab"), re.findall(r"(?s)a.b", "a\nb"))
    print(re.findall(r"(?a)\w+", "né"), re.split(",", "a,b,c", 1), re.split(",", "a,b,c", maxsplit=1))
    print(re.sub("a", "b", "aaa", count=1), re.sub("a", r"\t\.\101\n", "xax"), re.sub("(a)", r"<\1\g<1>>", "xax"))
    commas = re.compile(",")
    print(commas.split("a,b,c", 1), commas.split("a,b,c", maxsplit=1), commas.sub("-", "a,b,c", count=1))


def both_patterns() -> None:
    text_pattern = re.compile(",")
    data_pattern = re.compile(b",")
    for pattern, data in [(text_pattern, "x,y"), (data_pattern, b"x,y")]:
        print(pattern.split(data), pattern.findall(data))


def split_with(pattern, data) -> None:
    print(re.split(pattern, data), re.findall(pattern, data))


def split_bytes_with(pattern, data) -> None:
    print(re.split(pattern, data))


def parsed() -> None:
    for base in [1, 37, -5, 10, 36]:
        try:
            print(int(b"10", base))
        except ValueError as error:
            print(error)
        try:
            print(int("10", base))
        except ValueError as error:
            print(error)
    print(int(b"0x1f", 0), int("0x1f", 0), int("0b101", 0), int("0o17", 0), int(" -0X_1F ", 0), int("00", 0), int("1_000"))
    for bad in ["010", "1__0", "_10", "10_", "0x", "+-1"]:
        try:
            print(int(bad, 0))
        except ValueError as error:
            print(error)


def decode_as(data, encoding) -> str:
    try:
        return data.decode(encoding)
    except LookupError as error:
        return str(error)


def codec_names() -> None:
    print(decode_as(b"a", "nosuchcodec"), decode_as(b"a", "UTF-8"), decode_as(b"a", "Latin 1"))
    for handler in ["nosuchhandler"]:
        try:
            print(b"\xff".decode("utf-8", handler))
        except LookupError as error:
            print(error)
        try:
            print("é".encode("ascii", handler))
        except LookupError as error:
            print(error)
        print(b"a".decode("utf-8", handler))
    odd = b"\x85\xa0\xad".decode("latin-1")
    print([odd], repr("\u200b\u2028\ue000\U000e0001\u0378é日\U0001f600"))


def joined_choice() -> None:
    print(",".join([] if len("a") > 5 else ["q"]), b",".join([] if len("a") > 5 else [b"q"]))
    for value in [] if len("a") > 5 else [1]:
        print(value)


class Lines:
    def __init__(self, data):
        self.data = data

    def lines(self):
        parts = self.data.split(b"\n")
        self.data = parts.pop()
        return iter(parts)


class DecodedLines(Lines):
    def lines(self):
        for line in super().lines():
            try:
                yield line.decode()
            except UnicodeDecodeError:
                self.give_up()

    def give_up(self):
        print("cannot decode")
        raise


def raise_again() -> None:
    raise


def again() -> None:
    buffer = DecodedLines(b"a\nb\nrest")
    print(list(buffer.lines()), buffer.data)
    try:
        print(list(DecodedLines(b"ok\n\xff\n").lines()))
    except UnicodeDecodeError as error:
        print("caught", error)
    try:
        try:
            b"\xff".decode()
        except UnicodeDecodeError:
            try:
                raise KeyError("inner")
            except KeyError:
                pass
            raise_again()
    except UnicodeDecodeError:
        print("caught again")
    try:
        raise_again()
    except RuntimeError as error:
        print(error)


def percent() -> None:
    line = b"Ol\xe9"
    count = 3
    print("got %s" % line)
    print("%d bytes: %r" % (count, line))
    print("%(a)s-%(b)03d" % {"a": "x", "b": 7}, "%5.1f|" % 2.25, "%s %%" % [1, 2], "%x" % 255)
    template: list = ["%s and %s", 1]
    print(template[0] % (1, "two"))


line_values: list = ["aa a\n\tq", 1]
odd_text(line_values[0])
odd_text_known()
list_values: list = [[3, 1, 3], 1]
odd_lists(list_values[0])
odd_lists_known()
binary_files()
escapes()
both_patterns()
split_with(",", "a,b")
split_with(b",", b"c,d")
split_bytes_with(b",", b"q,r")
parsed()
codec_names()
joined_choice()
again()
percent()
