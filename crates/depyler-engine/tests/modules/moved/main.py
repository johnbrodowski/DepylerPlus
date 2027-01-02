import importlib

import old.core
import old.core as c
import old.loaded
from old import core, update
from old.core import Box as B
from new.core import Box, update as u2
import new.core as n

third = importlib.import_module("new.core")
print(update(2), u2(1), c.LIMIT, n.LIMIT, core.LIMIT, old.core.LIMIT, old.loaded.LIMIT, third.LIMIT)
b = B(4)
print(b.n, isinstance(b, Box))
from new.hooks import Revoked, hook

print(hook())
try:
    raise Revoked("gone")
except Revoked as e:
    print(e)
print(getattr(n, "LIMIT", 0), getattr(n, "MISSING", None), getattr(n, "update", None) is not None)
strict = getattr(n, "strict", None)
if strict is None:
    print("no strict")
