"""Stock."""
import itertools
from dataclasses import dataclass

print("stock loads", __name__)

count = 0
REGISTRY = []


class Error(Exception):
    pass


@dataclass
class Item:
    name: str
    price: int


def describe(item):
    return f"stock {item}"


def add():
    global count
    count += 1


def current():
    return count


def fail():
    raise Error("empty shelf")


def register(name):
    REGISTRY.append(name)
    return name


register("first")


def never_used():
    import subprocess
    return subprocess.Popen.something_unsupported(*[], **{})


class NeverUsed(dict):
    def __missing__(self, key):
        return super().__missing__(key)

    def __reduce_ex__(self, protocol):
        yield from self
