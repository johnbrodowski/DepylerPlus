# Found by review: a list of whole numbers stays one however it is shared, a
# type that would contain itself does not stop the converter, and a few things
# done to dicts, sets, iterators and exceptions


def total(x):
    s = 0
    for v in x:
        s = s + v
    return s


def report(rows: dict[str, float]) -> None:
    for k in rows:
        print(k, round(rows[k], 2))


def halves(x: list[float]) -> float:
    s = 0.0
    for v in x:
        s += v / 2
    return s


def numbers() -> None:
    a: list[int] = [1, 2]
    b: list[float] = [1.5]
    c = a + b
    print(c)
    print(a)
    print(total(a), total(b), halves(a))
    print(a, b, a[0] // 2)
    for row in [a, b]:
        print(row)
    either = b if len(a) > 1 else a
    print(either, a)
    stock: dict[str, int] = {"apples": 3}
    report(stock)
    print(stock)
    print("boxes:", stock["apples"] // 2)
    mixed: list[float] = [2.5]
    whole: list[int] = [25, 3]
    for v in mixed + whole:
        print(round(v), round(v, 1), round(v, -1))
    n: list[int] = [1, 2]
    print(n == [1.0, 2.0], n < [1.5])
    print(n)
    p = [1, 2]
    q = [2.5]
    print(total(p), total(q), p, q)
    big: list[int] = [9007199254740993]
    print(total(big), total([0.5]))
    print(big)


def dump(x):
    print(x)


def walk(d):
    for k, v in d.items():
        print(k)
        if isinstance(v, dict):
            walk(v)


def count(d):
    return len(d)


def depth(t):
    if not t:
        return 0
    return 1 + max(depth(c) for c in t)


def itself() -> None:
    m: list[list[int]] = [[1, 2], [3, 4]]
    dump(m)
    dump(m[0])
    for row in m[::-1]:
        print(row)
    k = [[1]]
    dump(k)
    dump(k[0])
    tree: dict[str, dict] = {"a": {"b": {}}}
    walk(tree)
    graph: dict[str, dict[str, int]] = {"a": {"b": 1}}
    print(count(graph), count(graph["a"]))
    print(depth([[[]], []]))
    d = {}
    d["self"] = d
    print(d)
    lone = []
    lone.append(lone)
    lone.append(1)
    print(lone, len(lone))


def copies() -> None:
    primes: list[int] = [0, 0, 1, 1, 0, 1]
    print("first: %s" % primes[:3])
    print("first: {}".format(primes[1:4]))
    print([primes[:2], "s"])
    print("all: %s" % primes.copy())
    primes.append(7)
    print(primes, primes[0] + 1)


class Gone(OSError):
    pass


class Closed(Exception):
    pass


class Low(Exception):
    def __init__(self, left: int) -> None:
        super().__init__("low", left)


def exceptions() -> None:
    try:
        raise Gone("bye")
    except OSError as e:
        print(e, e.args, repr(e))
    try:
        raise Closed(2, "x")
    except Exception as e:
        print(e, e.args, repr(e))
    try:
        raise Closed
    except Exception as e:
        print(e, e.args, repr(e))
    try:
        raise Low(3)
    except Exception as e:
        print(e, e.args, repr(e))


def sizes() -> None:
    d = {1: 1}
    try:
        for k in d:
            d[k + 10] = 1
    except RuntimeError as e:
        print("RuntimeError", e)
    print(len(d))
    try:
        for k, v in d.items():
            d.pop(k)
    except RuntimeError as e:
        print("RuntimeError", e)
    print(len(d))
    s = {1, 2}
    try:
        for x in s:
            s.add(x + 10)
    except RuntimeError as e:
        print("RuntimeError", e)
    print(len(s))
    d = {"a": 1, "b": 2}
    try:
        print([d.pop(k) for k in d])
    except RuntimeError as e:
        print("RuntimeError", e)
    # changing a value is not changing the size
    d = {"a": 1, "b": 2}
    for k, v in d.items():
        d["b"] = 5
        print(k, v)
    for k in d:
        d[k] += 1
    print(d)
    # leaving the loop asks for no more, so nothing is raised
    for k in d:
        d["c"] = 3
        break
    print(d)
    for k in list(d):
        del d[k]
    print(d)
    t = {1: 2, 3: 4}
    try:
        for k in t:
            del t[k]
            t[k + 100] = 0
    except RuntimeError as e:
        print("RuntimeError", e)


def iterators() -> None:
    a = [[1], [2]]
    it = iter(a)
    next(it)
    a.append([3])
    print(list(it))
    d = {1: 2}
    keys = iter(d)
    d[3] = 4
    try:
        next(keys)
    except RuntimeError as e:
        print("RuntimeError", e)


def main():
    numbers()
    itself()
    copies()
    exceptions()
    sizes()
    iterators()


main()
