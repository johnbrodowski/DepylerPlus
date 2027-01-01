try:
    import no_such_numbers as np
    HAVE = True
except ImportError:
    HAVE = False
try:
    from no_such_json import dumps as encode
except ImportError:
    from plain import encode


def mean(xs: list[float]) -> float:
    if HAVE:
        return float(np.mean(xs))
    return sum(xs) / len(xs)


def double(x: int) -> int:
    return x * 2
