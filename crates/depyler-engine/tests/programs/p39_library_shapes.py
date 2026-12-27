import functools
import re
from typing import Protocol, final


class Decodes(Protocol):
    """Anything with a decode method."""

    def decode(self) -> object: ...


def show(value: Decodes) -> None:
    print(value.decode())


class Unused:
    """Nothing here is used, so nothing here has to be supported."""

    pattern = re.compile(r"[a-z]+")
    empty = hash(range(0, 0))


@final
class Sealed:
    def __init__(self, n: int):
        self.n = n


show(b"abc")
print(Sealed(3).n)
