# classes written inside classes and functions
from dataclasses import dataclass


class Outer:
    class Kind:
        small = 1

        def __init__(self, n: int = 0):
            self.n = n

    @dataclass
    class Point:
        x: int
        y: int = 0

    class Failed(ValueError):
        pass

    default = Kind(7)

    def make(self, n: int):
        return Outer.Kind(n)


print(Outer.default.n, Outer().make(3).n, Outer.Kind.small, Outer.Kind(2).small)
print(Outer.Point(1, 2), isinstance(Outer.default, Outer.Kind))
try:
    raise Outer.Failed("bad")
except Outer.Failed as e:
    print("caught", e)


def total(values: list) -> int:
    class Sum:
        def __init__(self):
            self.value = 0

        def add(self, n: int):
            self.value += n

    s = Sum()
    for v in values:
        s.add(v)
    return s.value


print(total([1, 2, 3]), total([4]))
