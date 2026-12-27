# `cls` is the class a class method was called on
from dataclasses import dataclass


class A:
    tag = "a"
    made = 0

    @classmethod
    def create(cls):
        return cls()

    @classmethod
    def which(cls) -> str:
        return cls.tag

    @classmethod
    def name(cls) -> str:
        return cls.__name__

    @classmethod
    def twice(cls) -> str:
        return cls.which() + cls.create().hi()

    def hi(self) -> str:
        return "A"


class B(A):
    tag = "b"

    def hi(self) -> str:
        return "B"


class C(B):
    tag = "c"


@dataclass
class Point:
    x: int = 0

    @classmethod
    def at(cls, x: int):
        return cls(x)


class Named(Point):
    pass


def ask(item: A) -> str:
    return item.which() + " " + item.create().hi() + " " + item.name()


print(B.create().hi(), B.which(), C.which(), C.create().hi())
print(B.name(), A.name(), C.twice())
for item in [A(), B(), C()]:
    print(ask(item))
print(Named.at(3), Point.at(4))
