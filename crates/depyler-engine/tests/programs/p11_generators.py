def count(n):
    for i in range(n):
        print("making", i)
        yield i
    print("done")


for value in count(3):
    print("got", value)


def naturals():
    n = 0
    while True:
        yield n
        n += 1


for n in naturals():
    if n > 4:
        break
    print(n)

for i, n in enumerate(naturals()):
    if i == 3:
        break
    print(i, n)

for a, b in zip(["x", "y"], naturals()):
    print(a, b)

stream = naturals()
print(next(stream), next(stream), next(stream))
print(next(x * x for x in naturals() if x > 5))
