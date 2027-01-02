"""What a path does when only the running program knows that it is one, and a program in a folder that is not there."""
import os
import subprocess
import tempfile
from pathlib import Path


def either(text):
    """A path, a str or None, which the converter cannot tell apart"""
    kinds = {"path": Path(text), "text": text, "none": None}
    return lambda kind: kinds[kind]


def tried(name, work):
    try:
        print(name, work())
    except TypeError:
        print(name, "TypeError")
    except (OSError, ValueError) as e:
        print(name, type(e).__name__, str(e).replace("\\\\", "/"))


old = os.getcwd()
with tempfile.TemporaryDirectory() as folder:
    os.chdir(folder)
    Path("a/b").mkdir(parents=True)
    Path("a/b/c.tar.gz").write_bytes(b"1")
    for text in ("a", "a/b/c.tar.gz", "a/none", ".", "~", "~/x", "/", "a/../a"):
        p = either(text)("path")
        print(text, p.is_symlink(), p.is_absolute(), p.as_posix(), [str(x).replace("\\", "/") for x in p.parts], p.exists())
        print(str(p.expanduser()) == os.path.expanduser(text).replace("/", os.sep), p.is_relative_to("a"), p.is_relative_to(Path("b")))
    c = either("a/b/c.tar.gz")("path")
    print(c.relative_to("a").as_posix(), c.relative_to(Path("a") / "b").as_posix())
    tried("outside", lambda: c.relative_to("b"))
    tried("nothing given", lambda: c.relative_to())
    print(c.write_bytes(b"\x00\xff\r\n"), c.read_bytes(), c.stat().st_size)
    tried("text as bytes", lambda: c.write_bytes("text"))
    b = either("a/b")("path")
    try:
        b.rmdir()
    except OSError as e:
        print("rmdir", type(e).__name__, e.filename == str(b))
    c.unlink()
    print(b.rmdir(), b.exists())
    tried("too many", lambda: b.rmdir(1))
    for name in ("no/such/program.exe", "no/program", "nosuchprogram", folder + "/no/x.exe"):
        try:
            subprocess.run([name, "1"])
        except OSError as e:
            print(type(e).__name__, e.errno)
    print(Path(os.devnull).exists(), either(os.devnull)("path").exists(), os.path.exists(os.devnull), Path(os.devnull).is_file())
    os.chdir(old)
