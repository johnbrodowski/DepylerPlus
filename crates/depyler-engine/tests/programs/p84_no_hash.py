"""Keys and set members that Python has no hash for: an error a program can catch."""
import json
from collections import Counter, deque

KINDS = {"a", "b"}
SIZES = {1, 2}
TABLE = {"a": 1, "b": 2}
given = json.loads('[[1], {"x": 1}, "a", 1, 1.0, null, true, "z", [], [[2]]]')


def tried(name, work, x):
    try:
        print(name, work(x))
    except TypeError as e:
        print(name, "TypeError:", e)
    except KeyError as e:
        print(name, "KeyError:", e)


def put(x):
    d = {}
    d[x] = 1
    return d


def grow(x):
    d = {"a": 1, 1: 5}
    d[x] += 1
    return d


def add(x):
    s = {"q"}
    s.add(x)
    return len(s)


def drop(x):
    s = {"a", 1}
    s.discard(x)
    return len(s)


def remove(x):
    s = {"a", 1, None}
    s.remove(x)
    return len(s)


def default(x):
    d = {"a": [1]}
    d.setdefault(x, []).append(2)
    return d


def delete(x):
    d = {"a": 1, 1: 2}
    del d[x]
    return d


def extend(x):
    d = {"k": 0}
    d.update([(x, 1)])
    return d


def widen(x):
    s = {"k"}
    s.update([x])
    return len(s)


for x in given:
    print("--", x)
    tried("in set", lambda v: v in KINDS, x)
    tried("not in set", lambda v: v not in KINDS, x)
    tried("in numbers", lambda v: v in SIZES, x)
    tried("in shown set", lambda v: v in {"a", "b"}, x)
    tried("in shown tuple", lambda v: v in ("a", "b"), x)
    tried("in shown list", lambda v: v in ["a", 1], x)
    tried("in dict", lambda v: v in TABLE, x)
    tried("get", lambda v: TABLE.get(v), x)
    tried("get or", lambda v: TABLE.get(v, 9), x)
    tried("index", lambda v: TABLE[v], x)
    tried("put", put, x)
    tried("grow", grow, x)
    tried("add", add, x)
    tried("drop", drop, x)
    tried("remove", remove, x)
    tried("setdefault", default, x)
    tried("delete", delete, x)
    tried("extend", extend, x)
    tried("widen", widen, x)
    tried("dict", lambda v: {v: 1, "k": 2}, x)
    tried("set", lambda v: len({v, "k"}), x)
    tried("dict of", lambda v: {k: 1 for k in [v, "k"]}, x)
    tried("set of", lambda v: len({k for k in [v, "k"]}), x)
    tried("set()", lambda v: len(set([v, "k"])), x)
    tried("dict()", lambda v: dict([(v, 1)]), x)
    tried("fromkeys", lambda v: dict.fromkeys([v, "k"], 0), x)
    tried("counter", lambda v: Counter([v, v])[v], x)
    tried("pair", lambda v: {(v, 1): 2}, x)
    tried("pop", lambda v: {"a": 1}.pop(v, None), x)

box = {"inner": {"a": 1}, "names": {"a"}}
for x in given:
    tried("loose in dict", lambda v: v in box["inner"], x)
    tried("loose in set", lambda v: v in box["names"], x)
    tried("loose get", lambda v: box["inner"].get(v), x)

for made in ([1], {"a": 1}, deque([1]), Counter("a"), (1, [2])):
    tried("kind", lambda v: v in KINDS, made)
