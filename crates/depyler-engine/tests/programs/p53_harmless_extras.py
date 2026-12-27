import functools
import typing
from functools import lru_cache


@lru_cache(maxsize=None)
def fib(n: int) -> int:
    return n if n < 2 else fib(n - 1) + fib(n - 2)


@functools.lru_cache(maxsize=16)
def twice(n: int) -> int:
    return n * 2


@typing.no_type_check
def add(a, b):
    return a + b


class Held:
    def __init__(self) -> None:
        self.done = False

    def __del__(self) -> None:
        self.done = True


class Journal(Held):
    def __init__(self, path: str) -> None:
        super().__init__()
        self.out = open(path, "w")

    def put(self, text: str) -> None:
        self.out.write(text)

    def close(self) -> None:
        if hasattr(self, "out") and not self.done:
            self.out.close()
            self.done = True

    def __del__(self) -> None:
        try:
            self.close()
        except OSError:
            pass
        super().__del__()


def write() -> None:
    left_open = Journal("journal.txt")
    left_open.put("kept")


def main() -> None:
    print(fib(40), twice(21), add(2, 3))
    write()
    print(open("journal.txt").read())
    shut = Journal("other.txt")
    shut.put("x")
    shut.close()
    shut.close()
    print(shut.done, open("other.txt").read())


main()
