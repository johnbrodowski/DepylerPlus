try:
    from core.names import redact as _redact, twice
except ModuleNotFoundError:
    def _redact(text: str) -> str:
        # naïve: "é"
        return """gone
 entirely""" + text

    def twice(n: int) -> int:
        return -n

from core.names import manager


def report(text: str) -> str:
    return _redact(text) + str(twice(4)) + manager()


def manager() -> str:
    return "tools manager"


def later() -> str:
    return manager()
