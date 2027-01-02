import copy
from collections import defaultdict
import json


def walk(items=None):
    try:
        for a in items:
            print(a)
        return [x for x in items]
    except TypeError as e:
        print("error:", e)
    return []


def pairs(given=None):
    return [(a, b) for a, b in given]


def deep(x):
    return copy.deepcopy(x)


print(walk())
try:
    pairs()
except TypeError as e:
    print(e)
row = json.loads('{"a": [1, {"b": [2, 3]}], "c": null, "d": "x", "e": 1.5}')
new = copy.deepcopy(row)
new["a"][1]["b"].append(4)
new["z"] = 1
print(row, new)
shared = [1]
both = {"p": shared, "q": shared, "t": (1, shared), "u": (1, 2), "s": {1, 2}}
twin = deep(both)
twin["p"].append(2)
twin["s"].add(3)
print(both, twin, twin["p"] is twin["q"], twin["t"][1] is twin["p"], twin["u"] is both["u"])
loop = [1, None]
loop[1] = loop
other = deep(loop)
print(other[1] is other, other is loop)
names = ["a", "b"]
more = copy.deepcopy(names)
more.append("c")
print(names, more, deep(5), deep("x"), deep(None))
counts = defaultdict(list)
counts["k"].append(1)
again = deep(counts)
again["new"].append(2)
again["k"].append(3)
print(dict(counts), dict(again))
mixed: dict[str, object] = {"n": [1, 2], "m": "t"}
d2 = copy.deepcopy(mixed)
d2["n"].append(3)
print(mixed, d2)

import json
for v in (float("nan"), [1.5, float("-inf")], {float("inf"): 1}, {"a": [1e300]}):
    for a in (True, False):
        try:
            print(json.dumps(v, allow_nan=a))
        except ValueError as e:
            print(e)
