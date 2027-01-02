LIMIT = 7


def redact(text: str) -> str:
    return "***" + text[-2:]


def twice(n: int) -> int:
    return n * 2


def manager() -> str:
    return "core manager"


class Shape:
    sides = 4

    def area(self, a: int) -> int:
        return a * a
