import sqlite3
from contextlib import closing
from collections import namedtuple
from enum import Enum, IntEnum


class Store:
    def __init__(self) -> None:
        self.conn = None

    def open(self) -> None:
        self.conn = sqlite3.connect(":memory:")
        self.conn.execute("CREATE TABLE t (n UNIQUE)")

    def add(self, n: int) -> int:
        with self.conn:
            cur = self.conn.execute("INSERT INTO t VALUES (?)", (n,))
            extra = [n, n + 1]
            text = "x" * n
        print(extra, text)
        return cur.lastrowid


s = Store()
try:
    s.add(1)
except TypeError as e:
    print(e)
s.open()
print(s.add(1), s.add(2))
try:
    s.add(2)
except sqlite3.IntegrityError as e:
    print(e, e.sqlite_errorcode, e.sqlite_errorname)
with closing(s.conn.cursor()) as cur:
    cur.execute("SELECT count(*) FROM t")
    print(cur.fetchone())
try:
    cur.execute("SELECT 1")
except sqlite3.ProgrammingError as e:
    print(e)
    try:
        e.sqlite_errorcode
    except AttributeError as a:
        print(a)


def show(params):
    print(params)


def pick():
    return [1, "x"][0]


def go(n):
    show((n, "open"))
    show(("a", "b"))


go(pick())
P = namedtuple("P", "a b")
p = P(1, "z")
print(p == (1, "z"), (1, "z") == p, p != (1, "z"), p in [(1, "z")], p == (1, 2), p == P(1, "z"))
for f in (lambda: 1 >= "a", lambda: [1, 2] > [1, "a"], lambda: (1,) <= ("a",), lambda: max([1, "b"]), lambda: min([1, "b"])):
    try:
        print(f())
    except TypeError as e:
        print(e)
print(max("ab", *["zz", "b"]), min(3, *[4, 2]), max(1, *[x for x in range(5)], key=lambda v: -v))
last: Exception | None = None
try:
    raise FileNotFoundError("x")
except OSError as exc:
    last = exc
print(isinstance(last, FileNotFoundError), isinstance(last, OSError), isinstance(last, ValueError))
db = sqlite3.connect(":memory:")


class Level(IntEnum):
    HIGH = 3


class Colour(str, Enum):
    RED = "red"


print(db.execute("SELECT ?, ?, ?", (Level.HIGH, Colour.RED, bytearray(b"xy"))).fetchone())
print(db.execute("-- nothing").lastrowid)
try:
    db.execute(None)
except TypeError as e:
    print(e)
db.close()
try:
    with db:
        print("not reached")
except sqlite3.ProgrammingError as e:
    print(e)
