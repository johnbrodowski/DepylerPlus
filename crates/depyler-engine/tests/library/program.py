import toy


def main():
    first = toy.Point(2, 3)
    second = first
    first.x = 10
    print(second.x, second.y)
    print(tuple(map(int, first)), sum(v for v in first))
    print(first == toy.Point(10, 3), first == toy.Point(0, 0))
    counter = toy.Counter()
    counter.add()
    counter.add(toy.STEP)
    counter.add(amount=2)
    print(counter.total())
    print(toy.draw.describe((1, 2)), toy.draw.describe(first), sep="; ")


main()
