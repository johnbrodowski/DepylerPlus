"""A report over a log file.

    report.py FILE...
"""
import collections
import json
from collections import defaultdict


class Tally:
    def __init__(self):
        self.seen = 0


def empty_row():
    return [0, 0]


def count(words):
    out = defaultdict(int)
    for w in words:
        out[w] += 1
    return out


def usage():
    return __doc__


got = count("b a b c b".split())
print(got, len(got), sum(got.values()))
print("zz" in got, got.get("zz"), got.get("zz", 5), len(got))
print(got["zz"], len(got), "zz" in got)
got.pop("zz")
del got["c"]
print(dict(got), got)

groups = defaultdict(list)
for w in ["aa", "bb", "ab"]:
    groups[w[0]].append(w)
print(groups)
print(groups["q"], groups)

kinds = defaultdict(lambda: [0, 0, 0])
for name, size in [("x", 2), ("y", 3), ("x", 4)]:
    kinds[name][0] += size
    kinds[name][1] += 1
for name, (total, times, rest) in kinds.items():
    print(name, total, times, rest)

per = defaultdict(lambda: defaultdict(int))
for layer, part in [(2, "gpu"), (1, "cpu"), (2, "gpu")]:
    per[layer][part] += 5
print([per[n]["gpu"] for n in sorted(per)])
print(per[1]["cpu"], per[1]["nothing"])

marks = defaultdict(set)
marks[1].add("a")
marks[1].add("a")
print(marks[1], marks[2])
text = defaultdict(str)
text["n"] += "ab"
print(text, text["other"] == "")
rows = defaultdict(empty_row)
rows["r"][1] = 7
print(rows["r"], rows["s"])
other = collections.defaultdict(float)
other["t"] += 1.5
print(other, json.dumps(other), other == {"t": 1.5})
again = other.copy()
print(again["new"], len(again), len(other))
again.clear()
print(again["after"], again)
plain = defaultdict()
try:
    plain["k"]
except KeyError as e:
    print("missing", e)
boxes = defaultdict(Tally)
boxes["one"].seen += 3
print(boxes["one"].seen, boxes["two"].seen, len(boxes))

stack = [1, 2, 3]
print(stack, stack.pop(), stack)

fields = dict(w.split("=", 1) for w in ["a=1", "b=x=y", "c="])
print(fields, int(fields.get("a", 0)), int(fields.get("zz", 0)))
try:
    dict(w.split("=") for w in ["a=1", "b"])
except ValueError as e:
    print(e)

with open("p55.tmp", "wb") as f:
    f.write(b"good\r\nbad \xff\xfe\x80 bytes \xe2\x82 cut \xf0\x9f\x98\nlast \xc3\xa9\n")
for way in ("strict", "replace", "ignore"):
    try:
        if way == "strict":
            with open("p55.tmp", errors="strict") as f:
                print([line for line in f])
        elif way == "replace":
            with open("p55.tmp", errors="replace") as f:
                print([line for line in f])
        else:
            with open("p55.tmp", errors="ignore") as f:
                print(f.read().split("\n"))
    except UnicodeDecodeError:
        print(way, "refused")

print(repr(usage()))


def kind_of(value):
    return type(value).__name__, type(value) is dict, isinstance(value, dict), isinstance(value, defaultdict)


extra = defaultdict(int)
extra["a"] = 1
left = {"q": 1} | extra
print(left["nothing"], left)
print(extra | {"z": 2}, {"a": 0} | {"b": 2})
d = {"a": 1}
print({"q": 1} | d, dict({"x": 0}, y=d["a"]))
print(kind_of(extra))
print(kind_of({"k": 1}))
print(isinstance(extra, defaultdict), isinstance(d, defaultdict), type(extra) is defaultdict, type(extra).__name__)
print(isinstance([extra, 5][0], defaultdict), type([extra, 5][0]).__name__)
print(defaultdict(), defaultdict(None), dict(extra))
queues = defaultdict(collections.deque)
queues["a"].append(1)
print(queues)

xs = [1, 2]
print(xs, [xs.pop()])
ys = [1, 2]
print(ys, f"{ys.pop()}")
zs = [1, 2]
print([zs], zs.pop())
ws = [1, 2]


def get():
    return ws


print(get(), ws.pop())
vs = [1, 2]
print(vs, (vs.pop(),))

lines = ["a=1", "b=2"]
print(dict([line.split("=") for line in lines]))
print(dict([["c", "3"], ["d", "4"]]), dict([("e", 5)]))
loaded = json.loads('[["f", 1], ["g", 2]]')
print(dict(loaded), dict(json.loads('{"h": 3}')))
