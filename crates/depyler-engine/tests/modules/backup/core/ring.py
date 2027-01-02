from core import names

LABEL = "ring"

try:
    from core.names import redact as _hide
except ImportError:
    def _hide(text: str) -> str:
        return "fallback"


def spin(text: str) -> str:
    return LABEL + " " + _hide(text) + str(names.LIMIT)
