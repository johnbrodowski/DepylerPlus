# DEPYLER-ENGINE-SQLITE: Python's built-in database

**Done:** 2027-01-02

Of the 116 odysseus scripts, 8 that need only Python's own library stopped first at `sqlite3`, the
largest stop among those. It converts now. 2 of the scripts that used it convert and compile as a result
([the count](DEPYLER-ENGINE-ODYSSEUS.md)).

## How it works

The converted program loads the SQLite that the computer already has, while it runs
(`runtime/sqlite.rs`): `winsqlite3.dll`, which is part of Windows, or `libsqlite3` elsewhere. Nothing is
downloaded or added to the program. Only Windows was tried. Elsewhere, a computer without the library
gives an error at `sqlite3.connect`.

## What works

- `connect` with `timeout`, `isolation_level`, `check_same_thread` and `uri`.
- `execute`, `executemany`, `executescript`, `fetchone`, `fetchmany`, `fetchall`, and looping over a cursor.
- `commit`, `rollback`, `close`, `with db:`, `with closing(db)`, and the transactions Python begins by itself.
- `row_factory` with `sqlite3.Row` or a function, and rows by number, name, `dict(row)` and `keys()`.
- `lastrowid`, `rowcount`, `description`, `in_transaction`, `total_changes`.
- The exceptions, with Python's messages, `sqlite_errorcode` and `sqlite_errorname`.

## How it was checked

Against Python 3.12: about 80 small programs, then four separate reviews that tried 464 more. The
reviews reported 42 faults, some of them more than once. The ones in the database support were fixed,
and the rest were fixed, are refused, or are listed below or in
[where the engine stands](../engine-status.md).

The most important: a name given its value inside a `with` block and used after it, as in

```python
with db:
    cur = db.execute("INSERT INTO t VALUES (?)", (n,))
print(cur.lastrowid)
```

gave Rust that did not compile.

Older faults that turned up on the way and are fixed, none of them about databases:

- `isinstance(last, OSError)` said False where `last` is an exception or `None`.
- A `namedtuple` was never equal to a plain tuple.
- `"{} {}".format(*values)`, `max(5, *items)`, `len(*x)`, `zip(*rows, x)` and others took what `*`
  gives as one value. The first two work now, the others are refused.
- A function given tuples of different lengths could expect text where a number came.
- Messages said `<` where the program had `>`, `>=` or `<=`.

## Known differences

- A connection that is never closed is closed when nothing uses it. Python 3.12 can keep it, and
  the file, until later.
- The SQLite version is the computer's, not the one that comes with Python. `ANALYZE`, for one, makes an extra
  table with the one in Windows.
- `iter(cursor) is cursor` is False.
- An unsupported value is refused with Python's error, but a `frozenset`, `range` or `dict_keys` is
  called `set`, `tuple` or `list` in it.

Tests: `p92_database`, `p93_spread_and_renamed`, `p94_database_in_use`.
