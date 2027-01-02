def make(n: int) -> "Point":
    return Point(n)


class Point:
    def __init__(self, x: int) -> None:
        self.x = x

    def text(self) -> str:
        return "first " + str(self.x)


class Started:
    def __init__(self) -> None:
        self.n = 1


def label() -> str:
    return "from shapes"
