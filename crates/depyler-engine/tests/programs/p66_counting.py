import json
from collections import Counter, defaultdict
from typing import Any, Iterator, Optional

# reading what is not there gives 0 and adds nothing
counts: Counter[str] = Counter()
print(counts, len(counts), bool(counts), counts["none"], "none" in counts)
counts["kept"] += 1
counts["dropped"] += 2
counts["kept"] += 1
print(counts, counts["kept"] + counts["missing"], len(counts))
print(dict(counts), json.dumps(counts), json.dumps({"c": dict(counts)}))
print(counts.get("missing"), counts.get("missing", 7), counts.get("kept"))

# counting things
letters = Counter("mississippi")
print(letters, letters.most_common(2), letters.most_common(0), letters.most_common(-1), letters.most_common(99))
print(letters.most_common())
print(Counter(len(w) for w in ["a", "bb", "cc", "d", "eee"]))
print(Counter([1, 2, 1]), Counter((True, False, True)), Counter({"x": 3, "y": -1}), Counter(None), Counter(letters) == letters)
print(sorted(letters), sorted(letters.items()), list(letters.elements()), letters.total(), sum(letters.values()))

# update adds
letters.update("pp")
letters.update({"m": 10, "z": 0})
letters.update(["q"])
letters.update(Counter("zz"))
letters.update()
print(letters)
letters.subtract("pppp")
letters.subtract({"m": 20})
letters.subtract(Counter("i"))
print(letters, list(letters.elements()))

# a Counter somewhere a dict is expected stays a Counter
def merge(into: dict[str, int], more: dict[str, int]) -> None:
    into.update(more)
plain = {"a": 1}
merge(plain, {"a": 5})
counted = Counter("a")
merge(counted, {"a": 5})
print(plain, counted)

def show(x: Any) -> None:
    print(x, type(x).__name__, isinstance(x, dict), isinstance(x, Counter), isinstance(x, defaultdict))
show(Counter("ab"))
show({"a": 1})
print(type(counted), type(counted).__name__, isinstance(counted, Counter), isinstance(plain, Counter), isinstance(counted, dict))

# sums
a, b = Counter(x=3, y=1, n=-2), Counter(x=1, y=2, z=4, m=-5)
print(a + b, a - b, a | b, a & b)
c = a.copy()
c += b
print(c, a)
c = a.copy()
same = c
c -= b
print(c, same is c)
c = a.copy()
c |= b
print(c)
c = a.copy()
c &= b
print(c)

# equal when what is missing counts as 0, but only between Counters
print(Counter(a=1, b=0) == Counter(a=1), Counter(a=1, b=0) == {"a": 1}, Counter(a=1) == {"a": 1}, Counter("ab") != Counter("ba"))

# removing what is not there is no error; pop is
del counted["nothing"]
del counted["a"]
print(counted)
try:
    counted.pop("nothing")
except KeyError as e:
    print("KeyError", e)
print(counted.pop("nothing", 5), counted.setdefault("s", 2), counted)
counted.clear()
counted["again"] += 1
print(counted, counted["no"])

# one for each key
by: dict[str, Counter[str]] = defaultdict(Counter)
by["x"]["one"] += 1
by["x"].update(["one", "two"])
by["y"]["three"] += 1
print({k: dict(v) for k, v in by.items()}, by["x"].most_common(1))

# from values of a type only known while running
row = json.loads('{"tags": ["u", "v", "u"], "sums": {"u": 4}, "n": 2}')
tags = Counter(row["tags"])
tags.update(row["sums"])
tags["n"] += row["n"]
print(tags, tags.most_common(1))
for key, n in tags.most_common():
    print(key, n)
words: Counter[tuple[str, int]] = Counter()
words[("a", 1)] += 1
words[("b", 2)] += 3
print(words, max(words, key=words.get), max(words.values()))
half = Counter()
half["h"] += 0.5
half["h"] += 1
print(half, half["none"])

# what only a Counter has, asked of a plain dict that came in its place
def top(c: Counter[str]) -> Any:
    try:
        c.subtract({"a": 1})
        return c.most_common(1)
    except AttributeError as e:
        return str(e)
print(top(Counter("aab")), top({"a": 1}), top(defaultdict(int)))

# under another name, and added up with sum()
import collections as co
from collections import Counter as Tally, defaultdict as Filling, deque as Line
print(isinstance(Tally("a"), Tally), isinstance(Tally(), (list, Tally)), isinstance(Filling(int), Filling), isinstance(Line([1]), Line), isinstance({}, co.Counter))
print(sum((Tally(w) for w in ["ab", "bc"]), Tally()), sum([Tally("a"), Tally("aa")], Tally("z")))

# one inside another
few, many = Counter("ab"), Counter("aabc")
print(few <= many, few < many, few >= many, many > few, few < few, few <= few, Counter(a=-1) < Counter())
held: list[Any] = [few, many]
print(held[0] <= held[1], held[0] > held[1])

# with dicts that are not Counters: the answer is a plain dict
plain = {"b": 1}
def union(x: dict[str, int], y: dict[str, int]) -> dict[str, int]:
    return x | y
print(Counter("ab") | plain, plain | Counter("ab"), union(plain, {"c": 2}), union(Counter("a"), Counter("aa")))
counted: dict[str, int] = defaultdict(int)
counted["q"] += 1
print(union(counted, plain), union(Counter("ab"), counted))
snap = dict(Counter("ab"))
print(snap | {"z": 1})
snap.update((w, len(w)) for w in ["xx", "yyy"])
spread = {**Counter("ab"), "s": 1}
spread.update([("z", 1)])
filled: dict[str, int] = {}
filled.update(Counter("aab"))
filled.update([("a", 9)])
print(snap, spread, filled, filled | {"k": 1})

# how many, when it may be None
def best(c: Counter[str], n: Optional[int] = None) -> list[tuple[str, int]]:
    return c.most_common(n)
def most(c, n=None):
    return c.most_common(n)
print(best(Counter("abb"), 1), best(Counter("abb")), most(Counter("ab")))

# each is counted as it comes
kept: Counter[str] = Counter()
kept.update(w for w in ["a", "a", "a", "b"] if kept[w] < 2)
print(kept)
def walk() -> Iterator[str]:
    for w in "xxxy":
        if kept[w] < 2:
            yield w
kept.update(walk())
print(kept)
ports: Counter[int] = Counter()
try:
    ports.update(int(x) for x in ["80", "80", "http", "22"])
except ValueError as e:
    print("stopped:", e)
print(ports, ports.total())
grown = Counter("aab")
for w in grown.elements():
    grown["b"] += 1
    print(w, end=" ")
print(grown)

# floats add up as sum() adds them
print(Counter(a=0.1, b=0.2, c=0.3).total(), sum(Counter(a=0.1, b=0.2, c=0.3).values()))
mixed: list[Any] = [0.1, 1, 0.2, True, 0.3]
print(sum(mixed), sum(mixed * 7), sum(mixed, 5))

# of a type only known while running
loose: Any = Counter("aab")
loose.subtract(a=1)
print(loose, loose.most_common(n=1))
for wrong in (lambda: loose + 3, lambda: loose.nothing, lambda: list(Counter({"a": 1.5}).elements())):
    try:
        print(wrong())
    except (TypeError, AttributeError) as e:
        print(e)
