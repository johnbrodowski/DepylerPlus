import argparse
from pathlib import Path

SENSORS = {"wide": 1, "front": 2}


def positive(text):
    value = int(text)
    if value <= 0:
        raise ValueError("not positive")
    return value


def build():
    ap = argparse.ArgumentParser(
        prog="tool",
        description="Reads a sensor's module file and writes the table the camera driver "
        "reads. A long line that has to be wrapped, with a self-explanatory, "
        "well-known word or two -- and a dash.",
        epilog="See %(prog)s --help for more. Nothing else is written anywhere at all, ever.",
    )
    ap.add_argument("--sensor", "-s", required=True, choices=SENSORS, help="which sensor")
    ap.add_argument("module", type=Path, help="the module file")
    ap.add_argument("out", nargs="?", default="out.tab", help="where to write (default: %(default)s)")
    ap.add_argument("-v", "--verbose", action="count", default=0)
    ap.add_argument("-q", action="store_true", help="say less")
    ap.add_argument("-k", action="store_false", dest="keep")
    ap.add_argument("--mode", action="store_const", const="fast", default="slow")
    ap.add_argument("-t", "--tag", action="append", metavar="NAME", help="a tag; may be given again")
    ap.add_argument("--size", nargs=2, type=int, help="width and height")
    ap.add_argument("--scale", type=float, default="1.5")
    ap.add_argument("--count", type=positive, default=1, help="100%% of %(type)s")
    ap.add_argument("--files", nargs="*", default=[])
    ap.add_argument("--more", nargs="+")
    ap.add_argument("--level", type=int, choices=[1, 2, 3], nargs="?", const=2)
    ap.add_argument("--a-very-long-option-name-indeed", help="a help text that is long enough to need wrapping over two or three lines of the output")
    ap.add_argument("--hidden", help=argparse.SUPPRESS)
    ap.add_argument("--version", action="version", version="%(prog)s 1.0")
    return ap


def show(ap, line):
    try:
        args = ap.parse_args(line.split())
    except SystemExit as e:
        print("exit", e.code, "for", line)
        return
    print(str(args).replace("WindowsPath", "Path").replace("PosixPath", "Path"))
    print(args.module, args.module.suffix, args.sensor, args.verbose + 1, args.size)


def paths():
    ap = argparse.ArgumentParser(prog="paths")
    ap.add_argument("where", type=Path)
    here = ap.parse_args(["./p58.txt"]).where
    here.write_text("one\ntwo\n")
    with open(here) as f:
        print(len(f.readlines()), end=" ")
    print(here.name, here.stem, here.suffix, here.exists(), here.is_file(), here)
    print(here.parent / "x.y", Path(here).with_suffix(".bin"), here.with_name("z"), str(Path("./a/./b")).replace("\\", "/"), Path("."))
    print(here.read_text(), end="")
    here.unlink()
    print(here.exists())


def others():
    ap = argparse.ArgumentParser(prog="copy", formatter_class=argparse.ArgumentDefaultsHelpFormatter)
    ap.add_argument("sources", nargs="+", help="what to copy")
    ap.add_argument("target", help="where to")
    ap.add_argument("--buffer", type=int, default=4096, help="bytes at a time")
    for line in ["a b", "a b c d", "--buffer 1 a b", "a --buffer=2 b", "-- -a -b", "a -5", "a"]:
        try:
            print(ap.parse_args(line.split()))
        except SystemExit as e:
            print("exit", e.code)
    print(ap.format_help())
    raw = argparse.ArgumentParser(prog="raw", description="  kept\n    as written\n", formatter_class=argparse.RawDescriptionHelpFormatter, add_help=False)
    raw.add_argument("files", nargs="*", metavar="FILE")
    raw.add_argument("--color", "--colour", dest="color")
    raw.add_argument("--columns")
    print(raw.format_help())
    print(raw.parse_args(["x", "y", "--colum", "7"]))
    for line in ["--col red", "--colou=blue", "-z", "--colo red", "./a --colour b"]:
        try:
            print(raw.parse_args(line.split()))
        except SystemExit as e:
            print("exit", e.code)


if __name__ == "__main__":
    ap = build()
    print(ap.format_usage(), end="")
    ap.print_help()
    for line in [
        "--sensor wide m.bin",
        "-s front m.bin x.tab -vv -q -k --mode",
        "-sfront -vqk m.bin",
        "--sen=wide m.bin -t one --tag two --size 3 4 --scale=2 --count 7",
        "-s wide --files a b c --more d -- m.bin",
        "-s wide m.bin --level",
        "-s wide m.bin --level 3 --hidden h --a-very v",
        "-s wide m.bin --level 9",
        "-s wide m.bin --count 0",
        "-s wide m.bin --size 3",
        "-s wide m.bin --size 3 x",
        "-s back m.bin",
        "m.bin",
        "-s wide",
        "-s wide m.bin o extra",
        "-s wide m.bin --nope=1",
        "-s wide m.bin --mo",
        "-s wide m.bin -q=1",
        "--version",
    ]:
        show(ap, line)
    paths()
    others()
    try:
        ap.error("made up")
    except SystemExit as e:
        print("exit", e.code)
