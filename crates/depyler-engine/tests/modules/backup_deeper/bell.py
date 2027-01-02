import ring


def loud() -> str:
    return "loud " + str(ring.LEVEL)


def try_level() -> str:
    try:
        from ring import LEVEL as level
    except ImportError:
        level = -1
    return str(level)
