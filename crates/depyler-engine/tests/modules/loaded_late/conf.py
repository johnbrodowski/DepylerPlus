"""Settings worked out when they are loaded."""
import tally

ORDER = tally.note("conf")
LEVEL = ORDER * 10
NAMES = ["a", "b"]
NAMES.append(f"level {LEVEL}")
TEXT = """first
  second
last"""
for _name in ("x", "y"):
    NAMES.append(_name)


def describe():
    return f"{len(NAMES)} names, {TEXT!r}"


def grow(name):
    NAMES.append(name)
