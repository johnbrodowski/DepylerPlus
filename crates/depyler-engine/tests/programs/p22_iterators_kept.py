import itertools

it = iter([1, 2, 3, 4])
a = itertools.islice(it, 2)
print(list(it))
print(list(a))


def count():
    n = 0
    while True:
        yield n
        n += 1


s = itertools.islice(count(), 2, None)
print(next(s))
z = zip(count(), "ab")
print(list(z), list(z))
e = enumerate(count(), 1)
print(next(e), next(e))
c = itertools.chain([9], count())
print(next(c), next(c), next(c))
r = range(3)
print(list(r), list(r), len(r), r[1], 2 in r, sum(r))
for i in r:
    for j in r:
        print(i + j, end=" ")
print()

m = map(lambda v, f=10: v * f, [1, 2, 3])
print(list(m))
factor = 7
m2 = map(lambda v, f=factor: v * f, [1, 2, 3])
factor = 100
print(list(m2))
m3 = map(lambda v: v * factor, [1, 2])
factor = 2
print(list(m3))
print(sorted([3, 1, 2], key=lambda v, k=-1: v * k))

bad = map(int, ["x", "4", "y", "5"])
for _ in range(3):
    try:
        print(next(bad))
    except ValueError:
        print("bad")
print(list(bad))


def check(v):
    if v == 2:
        raise KeyError("two")
    return True


f = filter(check, [1, 2, 3])
try:
    print(list(f))
except KeyError as err:
    print("err", err)
print(list(f))
gens = []
for i in range(3):
    gens.append((x + i for x in range(2)))
for g in gens:
    print(list(g))
fs = [lambda x, i=i: x + i for i in range(3)]
print([fn(10) for fn in fs])
pairs = [sum(x + i for x in range(2)) for i in range(3)]
print(pairs, [list(map(lambda v: v + i, [1])) for i in range(2)])
