import contextlib
import os
import sqlite3
import tempfile
from pathlib import Path
from sqlite3 import Connection

SCHEMA = """
-- two tables
CREATE TABLE people (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE, age INTEGER);
CREATE TABLE notes (person INTEGER, body TEXT, score REAL, data BLOB);
"""


class Store:
    def __init__(self, path: Path) -> None:
        self.db = sqlite3.connect(path, timeout=10)
        self.db.row_factory = sqlite3.Row

    def add(self, name: str, age: int | None) -> int:
        cur = self.db.execute("INSERT INTO people (name, age) VALUES (?, ?)", (name, age))
        return cur.lastrowid

    def names(self) -> list[str]:
        return [row["name"] for row in self.db.execute("SELECT name FROM people ORDER BY name")]

    def find(self, name: str) -> dict | None:
        row = self.db.execute("SELECT * FROM people WHERE name = ?", (name,)).fetchone()
        return dict(row) if row is not None else None

    def close(self) -> None:
        self.db.close()


def count(db: sqlite3.Connection, table: str) -> int:
    return db.execute(f"SELECT COUNT(*) FROM {table}").fetchone()[0]


def transfer(db: Connection, fail: bool) -> str:
    try:
        with db:
            db.execute("UPDATE people SET age = age + 1")
            if fail:
                raise ValueError("stopped")
            return "kept"
    except ValueError as e:
        return f"undone: {e}"


def attempt(db: sqlite3.Connection, sql: str, params: tuple = ()) -> None:
    try:
        print("ok", db.execute(sql, params).fetchall())
    except sqlite3.IntegrityError as e:
        print("integrity:", e)
    except sqlite3.OperationalError as e:
        print("operational:", e, type(e).__name__)
    except sqlite3.Error as e:
        print("other:", type(e).__name__, e, isinstance(e, sqlite3.DatabaseError))


def files(folder: Path) -> None:
    path = folder / "people.db"
    store = Store(path)
    store.db.executescript(SCHEMA)
    print(store.add("Ann", 30), store.add("Bo", None), store.add("Cy", 41))
    print(store.names(), store.find("Bo"), store.find("Zed"))
    print("open transaction:", store.db.in_transaction)
    other = sqlite3.connect(str(path))
    print("seen from outside:", count(other, "people"))
    store.db.commit()
    print("after the commit:", count(other, "people"), store.db.in_transaction)
    print(transfer(store.db, True), store.find("Ann"))
    print(transfer(store.db, False), store.find("Ann"))
    store.add("Never kept", 1)
    store.close()
    print(count(other, "people"))
    other.close()
    with contextlib.closing(sqlite3.connect(path)) as again:
        print(again.execute("SELECT name, age FROM people ORDER BY id").fetchall())
    try:
        again.execute("SELECT 1")
    except sqlite3.ProgrammingError as e:
        print(e)
    os.remove(path)
    print(path.exists())


def values() -> None:
    db = sqlite3.connect(":memory:")
    cur = db.cursor()
    print(cur.rowcount, cur.lastrowid, cur.description, cur.arraysize)
    cur.execute("CREATE TABLE t (a, b)")
    cur.executemany("INSERT INTO t VALUES (?, ?)", [(1, "one"), (2, None), (3, "é中😀")])
    print(cur.rowcount, db.total_changes)
    cur.executemany("INSERT INTO t VALUES (?, ?)", ((n, n * 1.5) for n in range(4, 7)))
    for a, b in cur.execute("SELECT a, b FROM t"):
        print(a, repr(b))
    print(cur.execute("SELECT ?, ?, ?, ?", (True, 2.0, b"\x00\xff", "a\0b")).fetchone())
    print(cur.execute("SELECT :x + @y, $x", {"x": 4, "y": 5, "unused": 0}).fetchall())
    cur.execute("SELECT a FROM t ORDER BY a")
    print(cur.fetchone(), cur.fetchmany(), cur.fetchmany(2), next(cur), cur.fetchall(), cur.fetchone())
    print([d[0] for d in db.execute("SELECT a AS first, b 'the second' FROM t").description])
    print(db.execute("UPDATE t SET b = 0 WHERE a > 3").rowcount, db.execute("DELETE FROM t WHERE a = 1").rowcount)
    print(db.execute("SELECT SUM(a), MAX(b), AVG(a), COUNT(*), GROUP_CONCAT(a) FROM t").fetchone())
    db.rollback()
    print(db.execute("SELECT COUNT(*) FROM t").fetchone())
    db.isolation_level = None
    db.execute("BEGIN IMMEDIATE")
    db.execute("INSERT INTO t VALUES (9, 9)")
    db.execute("ROLLBACK")
    db.execute("INSERT INTO t VALUES (10, 10)")
    print(db.in_transaction, db.isolation_level, db.execute("SELECT * FROM t").fetchall())


def rows() -> None:
    db = sqlite3.connect(":memory:")
    db.row_factory = sqlite3.Row
    row = db.execute("SELECT 1 AS id, 'x' AS Name, NULL AS gone").fetchone()
    print(row["id"], row["NAME"], row[2], row[-1], row[0:2], len(row), row.keys())
    print(tuple(row), list(row), dict(row), {**row}, "x" in row, [v for v in row])
    a, b, c = row
    print(a, b, c, row == db.execute("SELECT 1 AS id, 'x' AS Name, NULL AS gone").fetchone(), type(row).__name__)
    for key in ("nope", 7):
        try:
            print(row[key])
        except IndexError as e:
            print("IndexError:", e)
    db.row_factory = lambda cursor, row: {d[0]: v for d, v in zip(cursor.description, row)}
    print(db.execute("SELECT 1 AS p, 2 AS q").fetchall())
    db.row_factory = None
    print(db.execute("SELECT 1, 2").fetchone())


def errors() -> None:
    db = sqlite3.connect(":memory:")
    db.execute("CREATE TABLE k (a INTEGER PRIMARY KEY, b NOT NULL, c CHECK (c > 1))")
    attempt(db, "INSERT INTO k VALUES (1, 1, 2)")
    attempt(db, "INSERT INTO k VALUES (1, 1, 2)")
    attempt(db, "INSERT INTO k VALUES (2, NULL, 2)")
    attempt(db, "INSERT INTO k VALUES (2, 2, 0)")
    attempt(db, "SELEC 1")
    attempt(db, "SELECT * FROM missing")
    attempt(db, "SELECT 1; SELECT 2")
    attempt(db, "SELECT ?")
    attempt(db, "SELECT ?", ([1],))
    attempt(db, "SELECT 1; -- done")
    attempt(db, "")
    try:
        raise sqlite3.DataError("made here")
    except sqlite3.DatabaseError as e:
        print(repr(e), e.args)
    try:
        sqlite3.connect(os.path.join("no", "such", "folder", "x.db"))
    except sqlite3.OperationalError as e:
        print(e)


with tempfile.TemporaryDirectory() as made:
    files(Path(made))
values()
rows()
errors()
