import collections.abc as abc
from collections import deque
from dataclasses import dataclass
from typing import Iterable, Optional


def show(v):
    print(isinstance(v, abc.Iterable), isinstance(v, abc.Sequence), isinstance(v, abc.Mapping))


show([1])
show("a")
show(b"a")
show((1, 2))
show({})
show({1})
show(deque())
show(3)
show(None)
print(isinstance([1], Iterable), isinstance("a", abc.Sequence), isinstance({}, abc.Mapping), isinstance(2.5, abc.Iterable))


def maybe(x: Optional[list]):
    print(isinstance(x, abc.Sequence), isinstance(x, (abc.Mapping, abc.Sequence)))


maybe([])
maybe(None)


class Same:
    def __eq__(self, other):
        return True


class Keyed(Same):
    def __hash__(self):
        return 1


@dataclass(frozen=True)
class Frozen:
    n: int


print(len({Keyed(), Keyed()}), len({Frozen(1), Frozen(1)}))
