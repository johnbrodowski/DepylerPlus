"""Writes python312.txt: the modules of Python 3.12 and the names in each.

Run `dump` with Python 3.12 on Windows and on Linux, then `join` on the two files:

    python -I python312.py dump windows.json
    python3.12 -I python312.py dump linux.json
    python -I python312.py join windows.json linux.json python312.txt
"""
import importlib
import inspect
import json
import pkgutil
import re
import sys
import warnings

# importing these does something, or they are large and not for programs
LEFT_ALONE = {"antigravity", "this", "idlelib", "lib2to3", "turtledemo", "test", "__main__", "ensurepip", "pydoc_data", "encodings", "venv"}
ONLY_ON_WINDOWS = {"_msi", "_overlapped", "_winapi", "_wmi", "msilib", "msvcrt", "nt", "winreg", "winsound"}


def dump(path):
    warnings.simplefilter("ignore")
    names, failed = {}, {}

    def add(module):
        try:
            found = importlib.import_module(module)
        except BaseException as e:
            failed[module] = [type(e).__name__, str(e), getattr(e, "name", None) or ""]
            return None
        known = set(dir(found))
        if "__getattr__" in vars(found):
            # it makes some names when asked: try every word in its source
            words = set(re.findall(r"[A-Za-z_]\w*", inspect.getsource(found)))
            known |= {w for w in words if hasattr(found, w)}
        names[module] = sorted(n for n in known if not n.startswith("__"))
        return found

    for module in sorted(sys.stdlib_module_names - LEFT_ALONE):
        found = add(module)
        for inner in pkgutil.walk_packages(getattr(found, "__path__", []), module + "."):
            if not any(part.startswith(("__", "test")) for part in inner.name.split(".")):
                add(inner.name)
    json.dump({"names": names, "failed": failed}, open(path, "w"))


def join(windows, linux, path):
    windows, linux = json.load(open(windows)), json.load(open(linux))
    lines = ["# Made by python312.py. A module and its names; * for one that cannot be listed.",
             "# + is only on Windows, - only elsewhere, ! what an import of it on Windows raises"]
    private = lambda module: any(part.startswith("_") for part in module.split("."))
    for module in sorted(LEFT_ALONE):
        lines.append(f"{module} *")
    for module in sorted(set(windows["names"]) | set(linux["names"])):
        here, there = windows["names"].get(module), linux["names"].get(module)
        mark = "-" if here is None else "+" if there is None and (module in ONLY_ON_WINDOWS or module.endswith(("windows_events", "windows_utils", "win32"))) else ""
        if private(module):
            lines.append(f"{mark}{module} *")
            continue
        both = [n for n in (there if here is None else here) if here is None or there is None or n in there]
        only = [f"+{n}" for n in here or [] if there is not None and n not in there]
        other = [f"-{n}" for n in there or [] if here is not None and n not in here]
        lines.append(" ".join([mark + module, *both, *only, *other]))
    for module, (kind, text, name) in sorted(windows["failed"].items()):
        if kind in ("ImportError", "ModuleNotFoundError"):
            if module not in linux["names"]:
                lines.append(f"-{module} *")
            lines.append(f"!{module} {kind} {name or '-'} {text}")
    open(path, "w", newline="\n").write("\n".join(lines) + "\n")


if __name__ == "__main__":
    dump(sys.argv[2]) if sys.argv[1] == "dump" else join(*sys.argv[2:])
