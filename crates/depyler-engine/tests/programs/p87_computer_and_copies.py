"""Finding Python, asking about files, copying them, and types by file ending."""
import json
import mimetypes
import os
import platform
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path


def shown(root, text):
    return str(text).replace(json.dumps(root)[1:-1], "ROOT").replace(root, "ROOT").replace("\\\\", "/").replace("\\", "/")


def tried(root, name, work):
    try:
        print(name, shown(root, work()))
    except shutil.SameFileError as e:
        print(name, "SameFileError", shown(root, e))
    except shutil.Error as e:
        print(name, "Error", len(e.args[0]), shown(root, sorted(e.args[0])[0][0]))
    except OSError as e:
        print(name, type(e).__name__, e.errno, shown(root, e))


def tree(root, folder):
    found = []
    for path in sorted(Path(folder).rglob("*")):
        found.append(path.relative_to(folder).as_posix() + ("/" if path.is_dir() else ":" + path.read_text(encoding="utf-8")))
    print(found)


out = subprocess.run([sys.executable, "-c", "import sys; print(sys.version_info[0], len(sys.argv), sys.argv[1])", "x y"], capture_output=True, text=True)
print(out.stdout.strip(), out.returncode)
python = sys.executable
print(bool(python), Path(python).is_absolute())
print(platform.machine() in ("AMD64", "ARM64", "x86_64", "arm64", "aarch64"))

with tempfile.TemporaryDirectory() as root:
    a, b = os.path.join(root, "a"), Path(root) / "b"
    os.makedirs(os.path.join(a, "sub", "deep"))
    for name, text in {"one.txt": "1", "two.db": "2", "sub/three.txt": "3", "sub/.env": "4", "sub/deep/x.sqlite3": "5", "empty.py": ""}.items():
        (Path(a) / name).write_text(text, encoding="utf-8")
    one = os.path.join(a, "one.txt")
    os_time = os.path.getmtime(one)

    tried(root, "copy2 name", lambda: shutil.copy2(one, os.path.join(root, "c2.txt")))
    print(os.path.getmtime(os.path.join(root, "c2.txt")) == os_time)
    tried(root, "copy2 path", lambda: shutil.copy2(Path(one), Path(root) / "c3.txt"))
    tried(root, "copy2 into", lambda: shutil.copy2(one, os.path.join(a, "sub")))
    tried(root, "copy2 path into", lambda: shutil.copy2(Path(one), Path(a) / "sub"))
    tried(root, "copy", lambda: shutil.copy(one, os.path.join(root, "c4.txt")))
    tried(root, "copyfile", lambda: shutil.copyfile(one, os.path.join(root, "c5.txt")))
    tried(root, "copyfile into", lambda: shutil.copyfile(one, a))
    tried(root, "same", lambda: shutil.copyfile(one, one))
    tried(root, "same by folder", lambda: shutil.copy(one, a))
    tried(root, "no source", lambda: shutil.copy(os.path.join(root, "no"), os.path.join(root, "z")))
    tried(root, "no source 2", lambda: shutil.copy2(os.path.join(root, "no"), os.path.join(root, "z")))
    tried(root, "no folder", lambda: shutil.copy(one, os.path.join(root, "no", "z")))
    tried(root, "folder", lambda: shutil.copy(a, os.path.join(root, "z")))
    print(sorted(os.listdir(root)))

    tried(root, "tree", lambda: shutil.copytree(a, b))
    tree(root, b)
    tried(root, "again", lambda: shutil.copytree(a, b))
    (b / "one.txt").write_text("changed", encoding="utf-8")
    tried(root, "over", lambda: shutil.copytree(Path(a), str(b), dirs_exist_ok=True))
    tree(root, b)
    shutil.copytree(a, b / "in" / "side", ignore=shutil.ignore_patterns("*.db", ".env", "*.sqlite*", "de?p"))
    tree(root, b / "in")
    tried(root, "no tree", lambda: shutil.copytree(os.path.join(root, "no"), os.path.join(root, "t")))
    os.makedirs(os.path.join(root, "bad", "one.txt"))
    os.makedirs(os.path.join(root, "bad", "one.txt", "one.txt"))
    tried(root, "blocked", lambda: shutil.copytree(a, os.path.join(root, "bad"), dirs_exist_ok=True))

    print(os.access(one, os.R_OK), os.access(one, os.R_OK | os.W_OK), os.access(os.path.join(root, "no"), os.F_OK), os.access(Path(a), os.X_OK))
    before = os.getcwd()
    os.chdir(a)
    print(os.path.exists("one.txt"), os.path.basename(os.getcwd()))
    os.chdir(Path(before))
    print(os.getcwd() == before)
    tried(root, "chdir", lambda: os.chdir(os.path.join(root, "no")))
    link = Path(root) / "link"
    try:
        link.symlink_to(Path(a))
        print("link", link.is_symlink(), (link / "one.txt").read_text(encoding="utf-8"))
        tried(root, "link again", lambda: link.symlink_to(a))
        link.unlink()
        print(link.exists(), os.path.exists(one))
    except OSError as e:
        print("no right to make links", e.errno)

for name in ["a.txt", "a.HTML", "b.tar.gz", "b.tgz", "c", ".txt", "dir.x/file", "a.json", "a.py", "a.md", "x.svgz", "http://h.io/p/q.png?x=1.txt#a.gif",
             "http://h.io/q.css;v=2", "https://h.io", "data:image/png;base64,AA", "data:,x", "data:x", "data:a/b;c=d,x", "C:x.pdf", "a.unknownending", "a.b.Z",
             "mailto:a.txt", "ünï.csv", "a.mp4", "a.jpg", "a."]:
    print(name.encode("ascii", "replace").decode(), mimetypes.guess_type(name), mimetypes.guess_type(name, strict=False)[0])
kind, packed = mimetypes.guess_type(Path("x/y.csv"))
print(kind and kind.startswith("text/"), packed)
