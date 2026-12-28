"""Values from the command line, and the paths among them, used as scripts use them."""

import argparse
import os
from pathlib import Path
from typing import List, Optional


def positive(text: str) -> int:
    value = int(text)
    if value < 1:
        raise argparse.ArgumentTypeError(f"{text} is not positive")
    return value


def build() -> argparse.ArgumentParser:
    ap = argparse.ArgumentParser(prog="p59")
    ap.add_argument("--n", type=positive, default=1)
    ap.add_argument("--twice", type=lambda s: int(s) * 2, default=0)
    ap.add_argument("--pair", nargs=2)
    ap.add_argument("-v", action="store_true")
    ap.add_argument("--both", type=int, nargs=2, choices=[1, 2])
    ap.add_argument("--x", metavar="")
    ap.add_argument("--where", type=Path, default=Path("p59dir"))
    return ap


def parse(argv: Optional[List[str]] = None) -> argparse.Namespace:
    return build().parse_args(argv)


def run(line: List[str]) -> None:
    try:
        args = parse(line)
    except SystemExit as e:
        print("exit", e.code)
        return
    print(str(args).replace("WindowsPath", "Path").replace("PosixPath", "Path"))


def values() -> None:
    args = parse([])
    for i, word in enumerate(["a", "b"], args.n):
        print(i, word)
    args = parse(["--n", "3", "--pair", "a", "-v"])
    print(("%s" % args.pair), args.n, args.v)
    d = vars(args)
    for key in sorted(d):
        if key != "where":
            print(key, d[key])
    build().print_help()


def files() -> None:
    where = parse([]).where
    where.mkdir(parents=True, exist_ok=True)
    one = where / "one.txt"
    one.write_text("first\nsecond\n", encoding="utf-8")
    print(one.read_text(encoding="utf-8"), end="")
    print(one.read_text("utf-8"), end="")
    with one.open("a", encoding="utf-8") as f:
        f.write("third\n")
    with one.open() as f:
        print([line.strip() for line in f])
    with one.open("rb") as f:
        print(len(f.read()) > 10)
    print(where.joinpath("a", "b").name, ("top" / where).name, Path("..").stem, Path("..").name)
    for item in sorted(where.iterdir()):
        print(str(item).replace("\\", "/"))
    for item in Path(".").iterdir():
        if str(item) == "p59dir":
            print("found", item)
    print(os.path.exists(""), os.path.isdir(""), os.path.isfile(""), os.path.exists(one))
    static = Path("p59dir") / "one.txt"
    print(os.path.exists(static), os.path.basename(static))
    one.unlink(missing_ok=True)
    one.unlink(missing_ok=True)
    os.remove(where / "one.txt") if os.path.exists(where / "one.txt") else print("gone")
    print(where.exists())


def stored() -> None:
    counts = {"a": 3}
    get = counts.get
    print(get("a") or 0, get("zz") or "none", get("zz") or 10)
    conf = {"name": "x", "port": 80}
    look = conf.get
    print(look("name"), look("nope"))
    holes = {"a": None, "b": 2}
    g = holes.get
    print(g("a"), g("b"), g("c"))


def maybe(n: int) -> Optional[bytearray]:
    return bytearray(b"a") if n else None


def data_of(box: List[bytearray]) -> bytearray:
    print("get")
    return box[0]


def more() -> bytes:
    print("data")
    return b"x"


def buffers() -> None:
    v = maybe(1)
    print(v == b"a", v != b"a", maybe(0) == b"a")
    box = [bytearray()]
    data_of(box).extend(more())
    held = data_of(box)
    held += more()
    print(held == b"xx")
    a = bytearray(b"ab")
    try:
        a[5] = 300
    except IndexError:
        print("index")
    except ValueError:
        print("value")


def main(argv=None) -> None:
    ap = argparse.ArgumentParser(prog="m")
    ap.add_argument("--k", default="d")
    print(ap.parse_args(argv).k)


if __name__ == "__main__":
    for text in [
        "--n 4 --twice 5",
        "--n 0",
        "--n q",
        "--pair a -v",
        "--both 3 x",
        "--both 3 1",
    ]:
        run(text.split())
    values()
    files()
    stored()
    buffers()
    main()
    main(["--k", "given"])
