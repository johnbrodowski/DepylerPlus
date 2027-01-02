"""A function that checks whether its argument is what its annotation says gets other things too."""
import json
from typing import Any


def status(error: dict[str, Any]) -> Any:
    if not isinstance(error, dict):
        return "no dict"
    return error.get("status", "none")


def path(name: str) -> str:
    if not isinstance(name, str):
        raise ValueError("a path must be a str")
    return name.upper() + "/"


def total(numbers: list[int], scale: float = 2.0) -> float:
    if isinstance(numbers, list) and isinstance(scale, float):
        numbers.append(1)
        return sum(numbers) * scale
    return -1.0


def count(n: int) -> int:
    if isinstance(n, bool) or not isinstance(n, int):
        return 0
    return n + 1


def names(words: set[str], pair: tuple[int, int] = (1, 2)) -> list[str]:
    if not isinstance(words, set) or not isinstance(pair, tuple):
        return ["?"]
    return sorted(words | {"z"}) + [str(pair[0] + pair[1])]


def shadow(x: str, xs: list[Any]) -> str:
    return x.upper() + str([isinstance(x, str) for x in xs])


def category(value: str) -> str:
    text = str(value or "").casefold()
    return "limit" if "limit" in text else "other"


def rounded(n: int, share: float) -> float:
    return int(n) + float(share)


class Reader:
    def read(self, data: bytes) -> str:
        return data.decode("utf-8") if isinstance(data, bytes) else "not bytes"


items = json.loads('[{"status": 5}, "text", 7, null, [1], {"other": 1}, true, 2.5]')
print([status(item) for item in items], status({"status": "ok"}))
for item in items:
    try:
        print(path(item))
    except ValueError as e:
        print(e)
mine = [1, 2]
print(path("a"), total(mine), mine, total(items[4]), items[4], total(items[2]), total([1], items[2]))
print([count(item) for item in items], count(4), names({"b", "a"}), names(items[1]), names({"q"}, items[1]))
print(shadow("a", items), Reader().read(b"abc"), Reader().read(items[1]))
print([category(item) for item in items], category("Over Limit"), category({"a": "LIMIT"}.get("a", "")))
print(rounded(2, 0.5), rounded(items[7], items[0]["status"]), rounded(json.loads('"12"'), json.loads('"1.5"')))
