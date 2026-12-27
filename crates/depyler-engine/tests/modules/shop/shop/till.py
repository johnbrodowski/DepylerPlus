from __future__ import annotations

from . import stock

count = 100


class Error(Exception):
    pass


def describe(item: stock.Item) -> str:
    return f"till {item.name}"


def total(items):
    return sum(i.price for i in items)


def fail():
    raise Error("no change")


def who():
    return __name__


if __name__ == "__main__":
    print("not printed")
