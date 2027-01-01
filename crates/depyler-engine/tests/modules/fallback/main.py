"""Each import here has something to fall back on."""
from tools import HAVE, mean, encode
import pack

# run as a program, this file is in no package
try:
    from .tools import double
    HOW = "package"
except ImportError as e:
    from tools import double
    HOW = "program"
    print(e)
print(HOW, double(4), HAVE, mean([1.0, 2.0]), encode([1]), pack.version, pack.BACKENDS)

# a module of the program's own, which needs what is not there
try:
    import heavy
    READY = True
except ImportError as e:
    READY = False
    print(type(e).__name__, e, e.name)
print(READY)

try:
    from tools import no_such_name
except ImportError:
    no_such_name = None
print(no_such_name)
