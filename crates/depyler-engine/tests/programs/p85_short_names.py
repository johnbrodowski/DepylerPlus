"""Variables with the short names a converter might use for its own."""
import os


def table(v, k, x, a, d, t, other):
    print(dict.fromkeys([v, k], 0), dict.fromkeys([k], v), dict.fromkeys("ab", x))
    print({**d, v: 1, "d": d}, {**{"p": 1}, k: len(d), **d})
    print({v: k for v, k in d.items()}, {x: a for x in (1, 2)})


def sets(other, s, a, v, x):
    other &= s
    print(sorted(other))
    other -= {x}
    print(sorted(other))
    other ^= s
    print(sorted(other))
    s &= other
    print(sorted(s))


def data(a, v, other):
    a += v
    v += a
    print(a, v)
    a.extend(v)
    v.extend(a)
    print(a, v)


def part(a, v, b):
    v[a:b] = b"xy"
    a_, b_ = 0, 1
    v[a_:b_] = b"q"
    print(v)


def window(v, a):
    data = bytearray(b"0123456789")
    data[v:a] = b"--"
    print(data)


def places(v, key):
    os.environ[v] = key
    os.environ[key] = v
    print(os.environ[v], os.environ[key])


def each(x, xs, i, item, out, made, f):
    print(list(map(lambda a: a + x, xs)), list(filter(lambda a: a > x, xs)))
    print(list(map(lambda a, b: a * x + b, xs, xs)))
    print(any(a > x for a in xs), all(a > x for a in xs), sum(a * x for a in xs))
    print(sorted(xs, key=lambda a: abs(a - x)), max(xs, key=lambda a: -abs(a - x)), min(xs, key=lambda a: (a % x, a)))
    print([i for i, a in enumerate(xs) if a == x], [(i, a, out, made) for a in xs[:1]])
    print(list(zip(xs, [x] * 3)), x in xs, i in xs, sum(xs, x))
    for a in map(lambda a: a - x, xs):
        print(a, end=" ")
    for a in filter(lambda a: a != x, xs):
        print(a, end=" ")
    print(f(x))


def until(x, made, done):
    left = [3, 2, x, 9]
    print(list(iter(lambda: left.pop(0) + made - made, x)), left, done)


table("v", "k", 7, "a", {"q": "r"}, 5, "o")
sets({1, 2, 3, 4}, {2, 3, 4, 5}, 0, 9, 3)
data(bytearray(b"ab"), bytearray(b"cd"), 1)
part(1, bytearray(b"abcdef"), 3)
window(2, 6)
places("DEPYLER_SHORT_V", "DEPYLER_SHORT_K")
each(3, [5, 3, 1, 8], 1, 2, 3, 4, lambda x: x * 2)
until(7, 1, "done")

x = 10
print(list(map(lambda a: a + x, [1, 2])), [n for n in filter(lambda a: a * 3 > x, [1, 4, 5])])
