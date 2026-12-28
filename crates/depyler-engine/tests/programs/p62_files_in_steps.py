"""Files read a step at a time, changed in place, and the calls that go with them."""
import json
import os
import pickle
from pathlib import Path


def attempt(what, action):
    try:
        print(what, "->", action())
    except OSError as e:
        print(what, "->", type(e).__name__, e.errno, isinstance(e, IOError), isinstance(e, EnvironmentError))
    except (ValueError, EOFError, StopIteration) as e:
        print(what, "->", type(e).__name__, e)


def loops():
    with open("p62msg.bin", "wb") as f:
        f.write(b"A: 1\nB: two\n\nbody here\nlast")
    with open("p62msg.bin", "rb") as f:
        for line in f:
            print(line, f.tell())
            if not line.strip():
                break
        print(f.read())
        f.seek(5)
        print([(n, line) for n, line in enumerate(f)], list(f), f.tell())
    with open("p62t.csv", "w") as f:
        f.write("name,size\none,1\ntwo,2\nthree,3\n")
    with open("p62t.csv") as f:
        header = next(f).strip().split(",")
        for line in f:
            print(dict(zip(header, line.strip().split(","))))
            if line.startswith("two"):
                break
        print(repr(f.readline()), next(f, "no more"))
        attempt("past the end", lambda: next(f))
    things = {"file": open("p62msg.bin", "rb"), "n": 1}
    f = things["file"]
    for line in f:
        print(line, f.tell())
        break
    print(f.read(3), f.name, f.mode, f.closed)
    f.close()
    print(f.closed)


def blocks():
    check, count = 0, 0
    with open("p62msg.bin", "rb") as f:
        for chunk in iter(lambda: f.read(4), b""):
            check += sum(chunk)
            count += 1
    print(count, check == sum(Path("p62msg.bin").read_bytes()))


def in_place():
    with open("p62p.bin", "wb") as f:
        f.write(b"abcdefghij")
    with open("p62p.bin", "r+b") as f:
        print(f.read(2), f.write(b"XY"), f.tell(), f.read(1), f.seek(-1, 2), f.write(b"Z!"), f.tell())
        print(f.seek(0), f.read())
    with open("p62p.bin", "w+b") as f:
        print(f.write(b"new\nlines\n"), f.seek(0), f.readline(), f.readlines())
    with open("p62p.bin", "a+b") as f:
        print(f.tell(), f.seek(1), f.write(b"end"), f.seek(0), f.read())
    print(Path("p62p.bin").write_bytes(b"short"), Path("p62p.bin").read_bytes(), Path("p62p.bin").stat().st_size)


def saved():
    with open("p62two.bin", "wb") as f:
        pickle.dump([1, "a", 2.5], f)
        pickle.dump({"k": (None, True)}, f)
        f.write(b"rest")
    with open("p62two.bin", "rb") as f:
        first = pickle.load(f)
        print(first, pickle.load(f), f.read())
        attempt("nothing left", lambda: pickle.load(f))
    with open("p62j.json", "wb") as f:
        f.write('\ufeff{"k": "é"}'.encode("utf-8"))
    with open("p62j.json", "rb") as f:
        print(json.load(f))


def folders():
    for name in ["p62w1/.", "p62w2/w3/.", "p62w4/w5/"]:
        os.makedirs(name)
        print(name, os.path.isdir(name))
    attempt("made already", lambda: os.makedirs("p62w1/."))
    os.mkdir("p62w1/x")
    attempt("mkdir again", lambda: os.mkdir("p62w1/x"))
    os.rename("p62p.bin", "p62w1/q.bin")
    print(os.path.exists("p62p.bin"), sorted(os.listdir("p62w1")))
    os.replace("p62w1/q.bin", "p62two.bin")
    print(Path("p62two.bin").read_bytes())
    attempt("rename nothing", lambda: os.rename("gone", "p62w1/q"))
    attempt("remove a full folder", lambda: os.rmdir("p62w1"))
    for name in ["p62w1/x", "p62w1", "p62w2/w3", "p62w2", "p62w4/w5", "p62w4"]:
        os.rmdir(name)
    print(os.path.exists("p62w1"), "p62two.bin" in os.listdir())


def closed_files():
    f = open("p62two.bin", "wb")
    f.close()
    f.close()
    attempt("write", lambda: f.write(b"x"))
    attempt("flush", lambda: f.flush())
    f = open("p62two.bin", "rb")
    f.close()
    attempt("lines", lambda: f.readlines())
    try:
        with f:
            print("not here")
    except ValueError as e:
        print(e)


def line_ends():
    with open("p62n.txt", "w", newline="") as f:
        f.write("a\r\nb\rc\nd")
    with open("p62n.txt", newline="") as f:
        print(f.readlines())
    with open("p62n.txt") as f:
        print(list(f))


def main():
    loops()
    blocks()
    in_place()
    saved()
    folders()
    closed_files()
    line_ends()
    for name in ["p62msg.bin", "p62t.csv", "p62two.bin", "p62j.json", "p62n.txt"]:
        os.remove(name)


main()
