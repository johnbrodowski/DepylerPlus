print("loading", __name__)
LIMIT = 3


def update(n: int) -> int:
    global LIMIT
    LIMIT += n
    return LIMIT


class Box:
    def __init__(self, n: int) -> None:
        self.n = n
