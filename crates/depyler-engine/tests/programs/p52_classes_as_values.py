import collections.abc as abc
import numbers
import typing
from dataclasses import dataclass


class A:
    @classmethod
    def helper(cls):
        return 1

    @classmethod
    def make(cls):
        return cls.helper() + 1

    def hi(self):
        return "A"


class B(A):
    @classmethod
    def make(cls):
        return super().make() * 10

    def hi(self):
        return "B" + super(type(self), self).hi()


class C(A):
    def hi(self):
        return "C" + super(self.__class__, self).hi()


class D(A):
    def hi(self):
        return "D" + super(__class__, self).hi()


class Stat:
    @staticmethod
    def f():
        return "A"


class Stat2(Stat):
    @staticmethod
    def f():
        return "B" + super(Stat2, Stat2).f()


class Model:
    @classmethod
    def describe(cls):
        return "I am " + cls.__name__

    @classmethod
    def build(cls, n):
        return [cls() for _ in range(n)]

    @classmethod
    def ordered(cls, items):
        def key(x):
            return -x

        return sorted(items, key=key), cls.__name__


class User(Model):
    @classmethod
    def describe(cls):
        return super().describe() + "!"

    def info(self):
        return super().describe()


class Admin(User):
    pass


class Point:
    def __init__(self):
        self.x = 0

    @classmethod
    def origin(cls):
        return cls()


class Pair(Point):
    def __init__(self, y):
        super().__init__()
        self.y = y


class Bag:
    def __len__(self):
        return 1

    def __iter__(self):
        return iter([1])


class Pouch(Bag):
    def __call__(self):
        return 1


class Tools:
    def hi(self):
        return "hi"


class Name(Tools, str):
    pass


class Num(Tools, int):
    pass


class Reprs:
    def __repr__(self):
        return "Reprs"

    def hello(self):
        return "hi"


@dataclass
class Item(Reprs):
    n: int = 1


@dataclass(unsafe_hash=True)
class Key:
    x: int = 0


def show(x):
    print(isinstance(x, abc.Iterable), isinstance(x, abc.Sized), isinstance(x, abc.Callable), isinstance(x, numbers.Integral), isinstance(x, typing.List), isinstance(x, abc.Sequence))


def is_kind(x, kinds):
    return isinstance(x, kinds)


def of_default(x, kind=A):
    return isinstance(x, kind)


print(B.make(), A.make(), B().hi(), C().hi(), D().hi(), Stat2.f())
print(User.describe(), Admin.describe(), Admin().info(), len(User.build(2)))
print(Model.ordered([1, 2, 3]), Point.origin().x, Pair(2).y)
print(A)
print(str(B), repr(A), f"{A} {B!r}")
x: A = B()
print(type(x))
print([A, B])
for v in [1, "s", [1], Bag(), Pouch(), None, {1: 2}]:
    show(v)
print(is_kind(B(), A), is_kind(A(), B), is_kind(A(), (B, A)), of_default(Point()))
print(Name().hi(), Num().hi())
print(Item(2).hello(), Item(2).n, Item(3))
print(len({Key(1), Key(1), Key(2)}))
for v in [1, "s", ValueError("v")]:
    print(isinstance(v, abc.Mapping), isinstance(v, abc.Sequence), isinstance(v, abc.Hashable))
