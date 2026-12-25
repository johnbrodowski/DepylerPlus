import itertools


def naturals():
    n = 1
    while True:
        yield n
        n += 1


squares = (n * n for n in naturals())
print(next(squares), next(squares))


def gen():
    for i in range(2):
        print("make", i)
        yield i


g = (x * 10 for x in gen())
print("before")
print(list(g))

nums = [1, 2, 3]
doubled = (n * 2 for n in nums)
nums.append(4)
print(list(doubled))

for x in map(lambda v: v * 10, naturals()):
    if x > 30:
        break
    print(x)


def trace():
    print("t1")
    yield 1
    print("t2")
    yield 2


m = map(str, trace())
print("mapped")
print(list(m))
f = filter(lambda v: v % 2 == 0, naturals())
print(next(f), next(f))
f2 = filter(None, [0, 1, 0, 2])
print(sum(f2))
print(list(map(lambda a, b: a + b, [1, 2], [3, 4])))
print(list(itertools.islice(naturals(), 3)))
print(list(itertools.islice(naturals(), 2, 10, 3)))
g2 = naturals()
print(list(itertools.islice(g2, 2)), list(itertools.islice(g2, 2)))
for v in itertools.islice(naturals(), 2):
    print(v)


def over(limit):
    factor = 3
    made = (i * factor for i in range(limit))
    factor = 5
    return list(made)


print(over(3))


def lines():
    try:
        yield 1
        yield 2
    finally:
        print("closed")


for v in lines():
    break
print("end")


def one():
    it = lines()
    print(next(it))


one()
print("after one")


def nested():
    try:
        yield from lines()
    finally:
        print("outer closed")


for v in nested():
    print("got", v)
    break
print("end2")


def never_started():
    try:
        yield 1
    finally:
        print("should not print")


def drop_it():
    never_started()


drop_it()


def unfinished():
    it = lines()
    for v in it:
        break
    print("still open")
    print(next(it))


unfinished()


def bad():
    for i in range(3):
        yield 10 // (1 - i)


try:
    for v in (x + 1 for x in bad()):
        print(v)
except ZeroDivisionError as e:
    print("caught", e)
