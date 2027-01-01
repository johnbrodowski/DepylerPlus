"""hashlib: every digest, fed whole and in pieces"""
import hashlib
import json
import os
from hashlib import md5, sha256 as digest_of
from pathlib import Path
from typing import Any

NAMES = ["md5", "sha1", "sha224", "sha256", "sha384", "sha512"]


# Every length around the ends of a block
def lengths() -> None:
    for name in NAMES:
        whole = hashlib.new(name)
        for n in (0, 1, 54, 55, 56, 57, 63, 64, 65, 110, 111, 112, 113, 127, 128, 129, 1000):
            data = bytes(i * 7 % 256 for i in range(n))
            whole.update(hashlib.new(name, data).digest())
        print(name, whole.name, whole.digest_size, whole.block_size, whole.hexdigest())


print(hashlib.md5(b"abc").hexdigest())
print(hashlib.sha1(b"abc").hexdigest())
print(hashlib.sha224(b"abc").hexdigest())
print(hashlib.sha256(b"abc").hexdigest())
print(hashlib.sha384(b"abc").hexdigest())
print(hashlib.sha512(b"abc").hexdigest())
print(hashlib.sha256().digest())
lengths()


# In pieces, the same as at once
def pieces(data: bytes, size: int) -> str:
    h = hashlib.sha256()
    for i in range(0, len(data), size):
        h.update(data[i:i + size])
        h.hexdigest()
    return h.hexdigest()


text = ("caf\u00e9 \U0001f600 " * 40).encode("utf-8")
print({pieces(text, n) for n in (1, 3, 63, 64, 65, 200, 1000)} == {digest_of(text).hexdigest()})
print(md5(text, usedforsecurity=False).hexdigest(), hashlib.md5(string=b"abc").hexdigest() == md5(b"abc").hexdigest())


# One object under two names, and a copy
def feed(h, part):
    h.update(part)
    return h


first = hashlib.sha1(b"a")
second = first
third = first.copy()
feed(second, b"b")
print(first.hexdigest() == hashlib.sha1(b"ab").hexdigest(), third.hexdigest() == hashlib.sha1(b"a").hexdigest())
print(first is second, first == third, first == second, bool(first), type(first).__name__)


# What the numbers are used for
def bucket(key: str) -> int:
    return int(hashlib.sha256(key.encode()).hexdigest()[:8], 16) % 100


print([bucket(f"alex:{i}") for i in range(8)])
print(hashlib.sha256(json.dumps({"b": [1, None], "a": "\u00e9"}, sort_keys=True).encode()).hexdigest()[:16])
print(hashlib.sha256(bytearray(b"abc")).hexdigest() == hashlib.sha256(b"abc").hexdigest())


# A file, read in pieces
def of_file(path: Path, name: str = "sha256") -> str:
    h = hashlib.new(name)
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(100), b""):
            h.update(chunk)
    return h.hexdigest()


def of_file_too(path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        while chunk := f.read(77):
            h.update(chunk)
    return h.hexdigest()


where = Path("p71.tmp")
where.write_bytes(text)
print(of_file(where) == of_file_too(where) == hashlib.sha256(where.read_bytes()).hexdigest(), of_file(where, "md5"))
with open(where, "rb") as f:
    print(f.read(3), hashlib.file_digest(f, "sha1").hexdigest() == hashlib.sha1(text[3:]).hexdigest(), f.read())
with open(where, "rb") as f:
    print(hashlib.file_digest(f, hashlib.sha512).hexdigest() == hashlib.sha512(text).hexdigest())
os.unlink(where)


# Kept in containers, in a class, and where the type is not known
class Store:
    def __init__(self) -> None:
        self.h = hashlib.md5()
        self.seen: set[str] = set()

    def add(self, data: bytes) -> bool:
        self.h.update(data)
        key = hashlib.sha1(data).hexdigest()
        fresh = key not in self.seen
        self.seen.add(key)
        return fresh


store = Store()
print([store.add(x) for x in (b"a", b"b", b"a")], store.h.hexdigest())
many = {name: hashlib.new(name) for name in ("md5", "sha1")}
for h in many.values():
    h.update(b"abc")
print({name: h.hexdigest() for name, h in many.items()})


def loose(x: Any) -> Any:
    return x


h = loose(hashlib.sha256(b"abc"))
h.update(loose(b"def"))
print(h.hexdigest() == hashlib.sha256(b"abcdef").hexdigest(), h.name, h.digest_size, len(h.digest()), h.copy().hexdigest()[:6])


# What goes wrong
def attempt(f) -> None:
    try:
        print(f())
    except (TypeError, ValueError, AttributeError) as e:
        print(type(e).__name__, e)


attempt(lambda: hashlib.sha256("text").hexdigest())
attempt(lambda: hashlib.sha256(loose("text")).hexdigest())
attempt(lambda: hashlib.sha256(loose(None)).hexdigest())
attempt(lambda: hashlib.sha1(loose(3)).hexdigest())
attempt(lambda: hashlib.new("nothing").hexdigest())
attempt(lambda: hashlib.new(loose("SHA-256"), b"abc").name)
attempt(lambda: hashlib.new(loose("sha-256")).name)
attempt(lambda: h.update("text"))
attempt(lambda: h.nothing)
