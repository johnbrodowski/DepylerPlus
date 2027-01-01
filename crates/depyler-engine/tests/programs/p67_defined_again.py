# a name that is given to more than one function: the latest one counts
from typing import overload


def area(x: int) -> int:
    return x


print(area(3))


def doubled(x: int) -> int:
    return area(x) * 2


def area(x: int) -> int:
    return x * x


print(area(3), doubled(3))

# one or the other
try:
    int("no number")

    def shout(text: str) -> str:
        return text
except ValueError:
    def shout(text: str) -> str:
        return text.upper() + "!"
print(shout("hey"))

if area(2) > 100:
    def size() -> str:
        return "big"
else:
    def size() -> str:
        return "small"
print(size())


def outer() -> tuple[int, int]:
    def step() -> int:
        return 1
    first = step()

    def step() -> int:
        return 2
    return first, step()


print(outer())


# written for type checkers, and not a second function
@overload
def same(x: int) -> int: ...
@overload
def same(x: str) -> str: ...
def same(x):
    return x


print(same(3), same("three"))
