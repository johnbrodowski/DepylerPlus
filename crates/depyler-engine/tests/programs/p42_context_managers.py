# `with` on the program's own objects
class Ctx:
    def __init__(self, name: str):
        self.name = name

    def __enter__(self):
        print("enter", self.name)
        return self

    def __exit__(self, exc_type, exc, tb):
        print("exit", self.name, exc_type is None, tb is not None)
        if exc is not None:
            print("saw", exc)


class Quiet:
    def __init__(self, *kinds):
        self.count = 0

    def __enter__(self) -> "Quiet":
        return self

    def __exit__(self, exc_type, exc, tb) -> bool:
        if exc_type is None:
            return False
        self.count += 1
        return issubclass(exc_type, KeyError)


class Lower(Ctx):
    def __enter__(self):
        print("lower")
        return super().__enter__()


class Silent:
    def __enter__(self):
        return 7

    def __exit__(self, *exc) -> None:
        print("silent done")


with Ctx("a") as c:
    print("body", c.name)

with Lower("low") as c:
    print("body", c.name)


def early(n: int) -> int:
    with Ctx("f"):
        if n > 0:
            return n * 2
        print("fell")
    return 0


print(early(2), early(0))

for i in range(3):
    with Silent() as value:
        if i == 0:
            continue
        if i == 2:
            break
        print("kept", i, value)

q = Quiet()
with q:
    print({"a": 1}["b"])
print("went on", q.count)

def fail(kind: str):
    if kind:
        raise ValueError(kind)


try:
    with q:
        fail("not quiet")
except ValueError as e:
    print("caught", e, q.count)

try:
    with Ctx("outer"):
        with Ctx("inner"):
            raise RuntimeError("deep")
except RuntimeError as e:
    print("got", e)


def outer() -> str:
    with Silent():
        return "from outer"


print(outer())
