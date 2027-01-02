# ring and bell import each other
import bell

LEVEL = 5


def ringing() -> str:
    return bell.loud()


def after() -> str:
    return bell.try_level()
