import pack.settings
from pack import settings
from pack.settings import touch

KEYS = ("JOBS_FILE", "USERS_FILE")


def protected():
    from pack import settings as constants
    found = {getattr(constants, name) for name in ("JOBS_FILE", "USERS_FILE", "APP_DB")}
    found.update(getattr(constants, name) + suffix for name in ("APP_DB",) for suffix in ("-wal", "-shm"))
    return sorted(found)


print(protected())
# a tuple with a name of its own, and a plain loop
for key in KEYS:
    print(key, getattr(settings, key), getattr(pack.settings, key).upper())


def pairs():
    out = []
    for (name, label) in (("LIMIT", "most"), ("BASE", "part")):
        out.append((label, getattr(settings, name)))
    return out


print(pairs())
# the value as it is at that moment
for name in ["seen", "LIMIT"]:
    touch()
    print(name, getattr(settings, name))
touch()
print([getattr(settings, n) for n in ("seen",)])
# a name the module does not have
print([getattr(settings, n, None) for n in ("LIMIT", "NOTHING")])
print([getattr(settings, n, "-") for n in ("NOTHING", "NEITHER")])
print(f"{[getattr(settings, n) for n in KEYS]}")
# looked up by a function inside
def later():
    made = []
    for name in ("JOBS_FILE", "USERS_FILE"):
        made.append(lambda name=name: name)
        show = lambda: getattr(settings, name)
        print(show())
    return len(made)


print(later())


class Holder:
    def __init__(self):
        self.LIMIT = 30


# not a module
print([getattr(h, "LIMIT") for h in (Holder(),)])
