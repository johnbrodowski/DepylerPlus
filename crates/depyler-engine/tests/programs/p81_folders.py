import fnmatch
import os
import shutil
import sys
import tempfile
from pathlib import Path, PurePosixPath

with tempfile.TemporaryDirectory(prefix="ody-") as directory:
    top = Path(directory)
    print(top.name.startswith("ody-"), len(top.name), top.is_dir(), top.is_symlink())
    (top / "a" / "b").mkdir(parents=True)
    (top / "a" / "one.js").write_text("1")
    (top / "a" / "b" / "two.js").write_text("2")
    (top / "a" / "b" / "three.TXT").write_text("3")
    (top / "zero.js").write_text("0")
    for pattern in ("*.js", "*/*.js", "**/*.js", "**", "a/b", "?.js", "a/[!x]/*.[jt]*"):
        print(pattern, sorted(p.relative_to(top).as_posix() for p in top.glob(pattern)))
    print(sorted(p.relative_to(top).as_posix() for p in top.rglob("*")))
    print((top / "a" / "one.js").relative_to(top / "a").parts, (top / "a").is_relative_to(top), top.is_relative_to(top / "a"))
    try:
        top.relative_to(top / "q")
    except ValueError as e:
        print(str(e).startswith("'"), "is not in the subpath of" in str(e))
    shutil.rmtree(top / "a")
    shutil.rmtree(top / "gone", ignore_errors=True)
    print((top / "a").exists())
    try:
        shutil.rmtree(top / "gone")
    except FileNotFoundError as e:
        print("gone", type(e).__name__)
print(Path(directory).exists())
for text in ("js/app.js", "/abs/x.tar.gz", "../up.js", "a//b/./c/", "", "//host/x", ".hidden", "a\\b.js"):
    p = PurePosixPath(text)
    print(repr(p), p.is_absolute(), p.as_posix() != text, ".." in p.parts, p.parts, p.suffix, p.name, p.stem, p.parent)
print(shutil.which("no_such_program_zz"), shutil.which("cmd" if os.name == "nt" else "sh") is not None)
print(fnmatch.fnmatch("a.py", "*.js"), fnmatch.fnmatchcase("A", "a"), fnmatch.fnmatch("x[1]", "x[[]1]"))
print(getattr(sys, "frozen", False), Path("a/../b").parts)
