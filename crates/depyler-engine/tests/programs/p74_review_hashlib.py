# What small programs in the style of real scripts showed
import argparse
import json
from pathlib import Path
from typing import Any, Iterable, Iterator

try:
    import hashlib
except ImportError:
    hashlib = None
try:
    import zlib as packer
    HAVE = True
except ImportError:
    packer = None
    HAVE = False
    why = "missing"
if hashlib is not None:
    print(hashlib.md5(b"a").hexdigest(), HAVE)
print("yes" if hashlib else "no", "no" if not packer else "yes", hashlib is None or 5, hashlib is not None and HAVE)


def digest(data: bytes) -> str:
    if hashlib is None:
        return "none"
    return hashlib.sha1(data).hexdigest()


print(digest(b"q"))

# a whole digest is a large number, and what is left of it a small one
for text in ("a", "b", "tenant-7"):
    whole = hashlib.sha256(text.encode()).hexdigest()
    print(int(whole, 16) % 100, int(whole, 16) % 7, int(whole[:16], 16) % 1000, int(whole[:8], 16) % 10, int("-" + whole, 16) % 97)
print(int("12", 0) % 5, int("0x1F", 16) % 10, int(" 1_0 ", 10) % 7, int("123456789012345678901234567890") % 1000, int("7") % -4)
print(int("123456789012345678901234567890") % -1000)
for bad in ("zz", ""):
    try:
        print(int(bad, 16) % 3)
    except ValueError as e:
        print("ValueError", e)
try:
    print(int("ff", 16) % 0)
except ZeroDivisionError as e:
    print("ZeroDivisionError", e)


class Key:
    def __init__(self, n: int) -> None:
        self.n = n

    def __hash__(self) -> int:
        return self.n

    def __eq__(self, other: object) -> bool:
        return isinstance(other, Key) and self.n == other.n


def hashed(x: Any) -> int:
    return hash(x)


print(hash(Key(12345)), hashed(Key(7)), hash(Key(-1)), hash(5), hash(-1), hash(True), hash(2.0) == hash(2), hashed(3), len({Key(1), Key(1)}))

print(json.dumps("a\x7fb\u00e9"), json.dumps("a\x7fb", ensure_ascii=False) == '"a\x7fb"')
print(json.loads("[1e2, -0, -0.0, 1.5E+3, 0, 10, 2e-2]"))
for bad in ("01", "1.", "-", "+1", "[1.e5]", "--1", "1e", "[.5]"):
    try:
        print(bad, json.loads(bad))
    except json.JSONDecodeError as e:
        print(bad, "JSONDecodeError", e)

# paths
print(Path("x.").suffix == "", Path("x.").stem, Path(".rc").suffix == "", Path("a.tar.gz").stem, Path("a.tar.gz").suffix, Path("..").stem)
print(Path("a.txt").with_suffix(".md"), Path("a").with_suffix(".md"), Path("a.b.c").with_suffix(""), Path("x.").with_suffix(".y"), Path("d/a.txt").with_name("b").name)
for make in (lambda: Path("a").with_suffix("json"), lambda: Path("a").with_suffix("."), lambda: Path("a").with_suffix(".x/y"), lambda: Path("a").with_name(""), lambda: Path("a").with_name("b/c"), lambda: Path("").with_name("q"), lambda: Path(".").with_suffix(".q")):
    try:
        print(make())
    except ValueError as e:
        print("ValueError", str(e).replace("WindowsPath", "PosixPath"))
print([p.name for p in sorted([Path("b"), Path("a/z"), Path("a"), Path("a b")])], Path("a/b") == Path("a/b"), len({Path("A"), Path("A")}))
ap = argparse.ArgumentParser()
ap.add_argument("--data", type=Path, default=Path("x/y/z"))
args = ap.parse_args([])
for p in args.data.parents:
    print(p.name, end=";")
print(args.data.parents[0].name, len(args.data.parents), Path("x") in args.data.parents, [p.name for p in args.data.parents[:2]], list(args.data.parents)[-1])
try:
    print(args.data.parents[3])
except IndexError as e:
    print("IndexError", e)

# a value of unknown type looked for among values of one type
rows = json.loads('[{"lang": "py", "n": 1}, {"n": 2.0}, {"lang": null, "n": "1"}, {"lang": 3, "n": true}]')
allowed = {"py", "js"}
names = {"py": 1}
numbers = {1, 2}
kinds = ["py", "c"]
for row in rows:
    lang = row.get("lang")
    print(lang in allowed, lang not in allowed, lang in names, lang in names.keys(), lang in kinds, row["n"] in numbers, row["n"] in names.values())


def doubled(items: list[int]) -> Iterable[int]:
    for x in items:
        yield x * 2


def read(text: str) -> Iterable[dict]:
    for line in text.splitlines():
        if line:
            yield json.loads(line)


def words(text: str) -> Iterator[str]:
    yield from text.split()


print(list(doubled([1, 2])), sum(doubled([3])), [row["a"] for row in read('{"a": 1}\n\n{"a": 2}\n')], next(iter(words("x y"))))
