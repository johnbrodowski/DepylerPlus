import os
import tally
from late import NOTE

ORDER = tally.note("heavy " + NOTE)
if ORDER > 0:
    os.environ.setdefault("LOADED_LATE_FLAG", str(ORDER))

import no_such_library_here

print("never shown")


def compute(x):
    return no_such_library_here.go(x)
