# What was imported before the name that is not there need not be supported
# where it is only used when all of them are

try:
    from signal import SIGTERM, NO_SUCH_SIGNAL
    HAVE = True
except ImportError:
    HAVE = False
if HAVE:
    print(SIGTERM, NO_SUCH_SIGNAL)
else:
    print("no signals")
