# A list, dict, set, deque or generator that passes through a place of unknown
# type is still the same object
from collections import deque


def add(box):
    box.append(2)


def mark(d):
    d["seen"] = True


def typed(values: list[int]) -> None:
    values.append(9)


def via(fn, arg):
    fn(arg)


def same(x):
    return x


def through(v: list[int]) -> list[int]:
    w: list[int] = same(v)
    w.append(4)
    return w


class Room:
    def __init__(self):
        self.members: list = []
        self.counts = [1]


def poke(thing):
    thing.members.append("x")
    thing.counts.append(2)


class Box:
    def __init__(self) -> None:
        self.kept = [1]

    def put(self, xs: list[int]) -> None:
        xs.append(5)

    def give(self) -> list[int]:
        return self.kept


def grow(groups):
    for g in groups.values():
        g.append(0)
    groups["new"] = [9]


def make(store: list[int]):
    def put(v):
        v.append(1)
        store.append(2)
    return put


def acc(x, seen=[]):
    seen.append(x)
    return seen


def handle(x):
    if isinstance(x, list):
        x.append(1)
    elif isinstance(x, dict):
        x["k"] = 1
    elif isinstance(x, set):
        x.add(1)


def note(index, key, v):
    index.setdefault(key, []).append(v)
    index.get(key).append(v + 1)


def extend_words(x):
    x.append("z")


def augment(x):
    x += [3]
    x *= 2


def augment_others(s, d):
    s |= {9}
    s -= {1}
    d |= {"b": 2}


def count():
    for i in range(4):
        print("make", i)
        yield i


def first(it):
    for x in it:
        print("got", x)
        break


def rest(it):
    for x in it:
        print("rest", x)


def push(q):
    q.append(2)
    q.appendleft(0)
    print(q, len(q))


def arguments():
    table = {"a": add, "m": mark}
    items = [1]
    table["a"](items)
    print(items)
    d = {}
    table["m"](d)
    print(d)
    nums = [1, 2]
    via(typed, nums)
    print(nums)


def returns():
    a = [1]
    b = through(a)
    b.append(5)
    print(a, b, a is b)


def attributes():
    r = Room()
    poke(r)
    print(r.members, r.counts)
    items = [r, 1]
    items[0].members.append("y")
    items[0].counts.append(3)
    print(r.members, r.counts)
    things = [Box(), "s"]
    mine = [0]
    things[0].put(mine)
    print(mine)
    got = things[0].give()
    got.append(7)
    print(things[0].kept, got)


def items_of_containers():
    nums: list[int] = [1]
    groups: dict[str, list[int]] = {"a": nums}
    holder = [groups, "x"]
    grow(holder[0])
    print(nums, groups)
    pair = (nums, 1)
    things = [pair, "q"]
    things[0][0].append(2)
    print(nums)


def closures_and_defaults():
    s = [0]
    f = make(s)
    t = [5]
    table = [f]
    table[0](t)
    print(s, t)
    funcs = {"a": acc}
    keep = [0]
    funcs["a"](1, keep)
    r = acc(2)
    acc(3)
    print(keep, r)


def narrowing():
    a = [0]
    b = {"z": 0}
    c = {0}
    for v in [a, b, c]:
        handle(v)
    print(a, b, sorted(c))


def support_values():
    idx: dict[str, list[int]] = {}
    calls = [note]
    calls[0](idx, "a", 1)
    print(idx)
    d = {}
    d["words"] = "a b c".split()
    extend_words(d["words"])
    print(d)
    words = "p q".split()
    extend_words(words)
    print(words)


def augmented():
    a = [1]
    augment(a)
    print(a)
    s = {1, 2}
    d = {"a": 1}
    augment_others(s, d)
    print(sorted(s), d)
    box = [a, "x"]
    box[0] += [7]
    print(a)
    b = a
    b *= 2
    print(a)
    u = {1, 2, 3}
    t = u
    t &= {1, 2}
    t -= {1}
    t ^= {5}
    print(sorted(u))


def generators():
    g = count()
    box = [g, "s"]
    first(box[0])
    rest(g)


def deques():
    d = deque([1])
    table = {"p": push}
    table["p"](d)
    print(d)
    print(d.popleft(), d)


def bump(x):
    x.append(1)


class Failed(Exception):
    def __init__(self, data: list[int]):
        self.data = data


class Base(Exception):
    def __init__(self, size: int):
        self.size = size


class Sized(Base):
    def __init__(self, data: list[int]):
        super().__init__(len(data))


def keep(xs: list[int], into):
    into.append(xs)


def elements():
    table: dict[str, list[int]] = {"a": [1], "b": [2]}
    calls = {"b": bump}
    for k, v in table.items():
        calls["b"](v)
    for v in table.values():
        calls["b"](v)
    ordered = sorted([[2], [1]])
    calls["b"](ordered[0])
    pairs = list(zip([[1]], [[2]]))
    calls["b"](pairs[0][1])
    print(table, ordered, pairs)


def spread(*args, **named):
    for x in args:
        bump(x)
    for v in named.values():
        bump(v)


def swap(pair):
    a, b = pair
    a.append(10)
    b.append(11)


def packed():
    p, q = [0], [9]
    spread(p, key=q)
    print(p, q)
    m, n = [1], [2]
    swap((m, n))
    swap([m, n])
    print(m, n)


def exceptions():
    values = [3]
    first = Failed(values)
    second = Sized(values)
    values.append(4)
    print(first, second, second.size)


def sets_in_list_places():
    s = {1, 2, 3}
    kept = []
    keep(s, kept)
    s.add(9)
    print(sorted(kept[0]))


arguments()
returns()
attributes()
items_of_containers()
closures_and_defaults()
narrowing()
support_values()
augmented()
generators()
deques()
elements()
packed()
exceptions()
sets_in_list_places()
