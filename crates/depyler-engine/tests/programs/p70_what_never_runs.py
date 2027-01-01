# what Python still takes from code after an import that fails
from typing import TYPE_CHECKING

count = 1
mode = "global"


def setup() -> None:
    try:
        import no_such_x
        global count
        count = 5
    except ImportError:
        count = 2


def rows():
    try:
        import no_such_x
        yield from no_such_x.rows()
    except ImportError:
        print("no rows")


def local_name() -> str:
    try:
        import no_such_x
        mode = "fast"
    except ImportError:
        pass
    return mode


setup()
print(count, list(rows()))
try:
    print(local_name())
except UnboundLocalError as e:
    print(e)

# used only after a check, so never
try:
    import no_such_numbers as np
    from no_such_maths import fast_sum

    def helper(v: int) -> int:
        return v + 1

    class Fancy(np.Thing):
        pass

    LIMIT = 3
    HAVE = True
except ImportError:
    Fancy = None
    HAVE = False


def total(xs: "np.ndarray"):
    if HAVE and isinstance(xs, np.ndarray):
        return np.sum(xs, axis=0)[0]
    return fast_sum(xs) if HAVE else sum(xs)


print(total([1, 2]), helper(1) if HAVE else "plain", Fancy() if Fancy else "no class")
for use in [lambda: LIMIT, lambda: helper(1)]:
    try:
        print(use())
    except NameError as e:
        print(type(e).__name__, e)


class Store:
    def __init__(self):
        try:
            import no_such_store
            self.client = no_such_store.connect("here", timeout=3)
            self.extra = 5
        except ImportError:
            self.client = None
        self.data: dict[str, str] = {}

    def put(self, key: str, value: str) -> None:
        if self.client is not None:
            self.client.set(key, value)
        else:
            self.data[key] = value

    def load(self, text: str):
        try:
            from no_such_json import loads
        except ImportError:
            from json import loads
        return loads(text)


store = Store()
store.put("a", "b")
print(store.data, store.extra if store.client else "slow", store.load("[1, 2]"))

# loaded when first needed
_lib = None


def lib():
    global _lib
    if _lib is None:
        try:
            import no_such_lib as _lib
        except ImportError:
            return None
    return _lib.make(3)


def need(name: str):
    try:
        import no_such_yaml
    except ImportError as e:
        raise RuntimeError("install it for " + name) from e
    return no_such_yaml.load(name)


def inner() -> int:
    import no_such_inner
    return 1


print(lib())
for call in [lambda: need("cfg"), inner]:
    try:
        print(call())
    except RuntimeError as e:
        print(e, "|", e.__cause__)
    except ImportError as e:
        print("from a call:", e)

# modules and names that Python itself does not have
for attempt in range(4):
    try:
        if attempt == 0:
            import __builtin__
        elif attempt == 1:
            from email.MIMEText import MIMEText
        elif attempt == 2:
            from json import no_such_name
        else:
            import xml.etree.ElementTree
        print("found")
    except ImportError as e:
        print(type(e).__name__, e.name)


class Bare(ImportError):
    pass


for error in [Bare("b"), ImportError("need it", name="foo"), ImportError("No module named 'x'")]:
    try:
        raise error
    except ImportError as e:
        print(e.msg, e.name)

# a library that only the annotations need
if TYPE_CHECKING:
    from no_such_frames import Frame


def same(x: "Frame") -> "Frame":
    return x


print(same(3))


# What a class that was never defined would have made
try:
    import no_such_engine

    FAST = True

    class Fast:
        def go(self):
            return no_such_engine.go()
except ImportError:
    FAST = False


def fast_uses(a):
    if FAST:
        print(Fast().go(), Fast().size, Fast()[0], Fast()[1:2], len(Fast()), not Fast())
        print(1 + Fast(), Fast() + 1, -Fast(), a in Fast(), f"{Fast()}", [i for i in Fast()])
        made = Fast()
        made.go(a)
        return Fast().inner.size
    return "slow"


def must_be_fast(a):
    return a + Fast(a).go()


print(fast_uses("x"))
try:
    print(must_be_fast("x"))
except NameError as e:
    print("stopped:", e)
