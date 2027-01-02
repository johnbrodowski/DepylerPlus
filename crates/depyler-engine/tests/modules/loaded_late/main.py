"""Modules that run code, loaded from functions, blocks and failing imports."""
import os
import tally

print("start")


def settings():
    import conf
    return conf.LEVEL, conf.NAMES, conf.describe()


def level_twice():
    from conf import LEVEL, grow
    grow("more")
    return LEVEL * 2


def try_heavy():
    try:
        from heavy import compute
        return compute(1)
    except ImportError as e:
        return f"no heavy: {e}"


def try_kit():
    try:
        import kit.engine
        return kit.engine.run()
    except Exception as e:
        return type(e).__name__


print("defined", tally.total())
print(try_heavy())
print(os.environ.get("LOADED_LATE_FLAG"), tally.total())
del os.environ["LOADED_LATE_FLAG"]
print(try_heavy())
print(os.environ.get("LOADED_LATE_FLAG"), tally.total())
print(settings())
print(level_twice())
print(settings())

if len(os.sep) == 1:
    import conf
    from late import NOTE, CHOICES
    print(NOTE, sorted(CHOICES), conf.LEVEL)

print(try_kit(), tally.total())
print(try_kit(), tally.total())

try:
    import broken
except ImportError:
    print("broken, but", tally.total())

import conf
import place
print(conf.NAMES, place.here(), place.PARENT == os.path.dirname(place.here()))
