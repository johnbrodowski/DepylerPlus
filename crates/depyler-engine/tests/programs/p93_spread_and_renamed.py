import json
import tempfile
from pathlib import Path


def spread() -> None:
    unknown = json.loads("[1, 2]")
    known = [3, 4]
    pair = (5, "x")
    print("{} {}".format(*unknown), "{1} {0}".format(*known), "{}{}{}".format(0, *pair))
    print("{}-{}-{last}".format(*known, last="end"))
    try:
        print("{} {} {}".format(*unknown))
    except IndexError as e:
        print(e)


def renamed(folder: Path) -> None:
    first = folder / "a.txt"
    first.write_text("one")
    second = first.replace(folder / "b.txt")
    print(second.name, first.exists(), second.read_text())
    first.write_text("two")
    print(first.replace(second).name, second.read_text())
    print(second.rename(folder / "c.txt").name, sorted(p.name for p in folder.iterdir()))
    try:
        first.rename(second)
    except FileNotFoundError as e:
        print(type(e).__name__, e.errno)


spread()
with tempfile.TemporaryDirectory() as made:
    renamed(Path(made))
