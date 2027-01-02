import importlib
import sys

_there = importlib.import_module("new.core")

sys.modules[__name__] = _there
