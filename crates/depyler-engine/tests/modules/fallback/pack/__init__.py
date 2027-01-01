try:
    from ._version import version
except ImportError:
    version = "0.0.0"
BACKENDS = ["plain"]
try:
    from .fast import run
    BACKENDS.append("fast")
except ImportError:
    pass
