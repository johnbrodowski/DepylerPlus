import json
from collections import Counter
from pathlib import Path
from typing import Any

rows = {"p": Path("a"), "n": [1, {"s": {3}}], "b": b"x"}
print(json.dumps(rows, default=str, sort_keys=True))
print(json.dumps(rows, default=lambda o: len(str(o)), indent=1))


class Point:
    def __init__(self, x, y):
        self.x = x
        self.y = y


def plain(o: Any) -> Any:
    if isinstance(o, Point):
        return {"x": o.x, "y": o.y}
    if isinstance(o, set):
        return sorted(o)
    raise TypeError(f"no form for {type(o).__name__}")


print(json.dumps([Point(1, Point({2, 1}, None))], default=plain))
for bad in (b"raw", b""):
    try:
        print(json.dumps({"k": bad}, default=plain))
    except TypeError as e:
        print("TypeError", e)
    try:
        print(json.dumps({"k": bad}))
    except TypeError as e:
        print("TypeError", e)
seen = []


def note(o):
    seen.append(type(o).__name__)
    return None


print(json.dumps([{1}, 2, [b""]], default=note), seen)
try:
    json.dumps({1}, default=lambda o: o)
except ValueError as e:
    print("ValueError", e)
count = 0


def counted(o):
    global count
    count += 1
    return count


print(json.dumps([{1}, {2}], default=counted), count, json.dumps({"a": 1}, default=None))
with open("p73.tmp", "w") as f:
    json.dump({"at": Path("x"), "c": Counter("aab")}, f, default=str)
print(open("p73.tmp").read())
try:
    print(json.dumps({(1, 2): 1}, default=str))
except TypeError as e:
    print("TypeError", e)
