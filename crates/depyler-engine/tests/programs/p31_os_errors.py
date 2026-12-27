# What an OSError holds, and which subclass an error number makes


def show(e: OSError) -> None:
    print(type(e).__name__, e)
    print(e.args, e.errno, e.strerror, e.filename, e.filename2)


def made(number: int, words: str):
    return OSError(number, words)


try:
    raise OSError(2, "gone")
except FileNotFoundError:
    print("caught")
except OSError as e:
    print("other", type(e).__name__)

for number in [1, 2, 3, 4, 10, 13, 17, 20, 21, 32, 999]:
    show(made(number, "why"))

show(OSError())
show(OSError("one"))
show(OSError(2, "no such", "x.txt"))
show(OSError(13, "no", None))
show(PermissionError(2, "kept"))
show(FileNotFoundError(2, "no such", "y.txt"))

try:
    open("definitely_not_here.txt")
except FileNotFoundError as e:
    show(e)

try:
    raise ProcessLookupError("none")
except OSError as e:
    print(repr(e))

try:
    raise OSError(2, "first", "z")
except OSError as e:
    print(repr(e))
    try:
        raise ValueError("second") from e
    except ValueError as second:
        print(second)
    show(e)
