"""Moving about in files of bytes, their sizes, and the errors of `os` calls."""
import os
import sys


class Reader:
    """Reads numbers from a file it was given."""

    def __init__(self, f, size):
        self.f, self.size = f, size

    def take(self, n):
        if n < 0 or self.f.tell() + n > self.size:
            raise ValueError("too short")
        return self.f.read(n)

    def left(self):
        return self.size - self.f.tell()


def attempt(what, action):
    try:
        print(what, "->", action())
    except OSError as e:
        print(what, "->", type(e).__name__, e.errno)
    except ValueError as e:
        print(what, "->", type(e).__name__, e)


def positions(name):
    with open(name, "wb") as out:
        print("wrote", out.write(b"abc\ndefgh\nxyz"), "now at", out.tell())
        out.write(bytearray(b"!!"))
        print("back to", out.seek(1), out.write(b"B"), out.tell())
    with open(name, "rb") as f:
        print(f.tell(), f.read(2), f.tell(), f.readline(), f.tell())
        print(f.seek(5), f.read(3), f.seek(-3, os.SEEK_END), f.read(), f.read())
        print(f.seek(2, os.SEEK_SET), f.seek(4, 1), f.seek(-1, os.SEEK_CUR), f.read(1))
        print(f.seek(100), f.tell(), f.read(3))
        attempt("before the start", lambda: f.seek(-1))
        attempt("too far back", lambda: f.seek(-500, 2))
        attempt("odd whence", lambda: f.seek(0, 7))
        f.seek(0)
        print([line for line in f], f.tell(), f.readlines())
        print("size", os.fstat(f.fileno()).st_size, os.stat(name).st_size, os.path.getsize(name))
    attempt("tell when closed", f.tell)
    attempt("seek when closed", lambda: f.seek(0))
    attempt("read when closed", lambda: f.read(1))
    attempt("readline when closed", lambda: f.readline())
    attempt("fileno when closed", lambda: f.fileno())


def appending(name):
    with open(name, "ab") as f:
        print("append from", f.tell(), f.write(b"++"), f.tell())
        print("not yet on the disk", os.fstat(f.fileno()).st_size)
        f.flush()
        print("now it is", os.fstat(f.fileno()).st_size)
    print(os.path.getsize(name))


def numbers(name):
    first, second = open(name, "rb"), open(name, "rb")
    a, b = first.fileno(), second.fileno()
    print(a != b, a > 2, first.fileno() == a)
    first.close()
    attempt("a closed one", lambda: os.fstat(a).st_size)
    print(os.fstat(b).st_size)
    second.close()
    attempt("no such number", lambda: os.fstat(987).st_size)


def text(name):
    with open(name, "w") as f:
        f.write("one\ntwo\n")
    with open(name) as f:
        print(f.readline().strip(), f.read().split(), f.seek(0), f.read().split())
        print(os.fstat(f.fileno()).st_size == os.path.getsize(name))


def system_errors(folder, name):
    other = os.path.join(folder, "other.bin")
    missing = os.path.join(folder, "missing")
    os.link(name, other)
    print(os.path.getsize(other) == os.path.getsize(name))
    attempt("link onto a file", lambda: os.link(name, other))
    attempt("link from nothing", lambda: os.link(missing, other))
    attempt("remove nothing", lambda: os.remove(missing))
    attempt("size of nothing", lambda: os.path.getsize(missing))
    attempt("list nothing", lambda: os.listdir(missing))
    attempt("folder over a file", lambda: os.makedirs(name, exist_ok=True))
    attempt("folder again", lambda: os.makedirs(folder))
    print(os.makedirs(folder, exist_ok=True))
    attempt("new over a file", lambda: open(name, "xb"))
    try:
        os.link(name, other)
    except OSError as e:
        print(e.filename == name, e.filename2 == other, len(e.args))
        print(str(e).endswith(f": {name!r} -> {other!r}"))
        print(str(e).startswith("[WinError 183]" if sys.platform == "win32" else "[Errno 17]"))
    os.unlink(other)
    print(sorted(os.listdir(folder)))


def through_a_class(name):
    size = os.stat(name).st_size
    with open(name, "rb") as f:
        r = Reader(f, size)
        print(r.take(2), r.left())
        attempt("too much", lambda: r.take(500))
        attempt("too little", lambda: r.take(-1))
        print(r.left())


def main():
    folder = "p60dir"
    os.makedirs(folder, exist_ok=True)
    name = os.path.join(folder, "data.bin")
    positions(name)
    appending(name)
    numbers(name)
    through_a_class(name)
    system_errors(folder, name)
    text(name)
    print(os.stat(name).st_mtime == os.path.getmtime(name) > 1_600_000_000)
    os.remove(name)


main()
