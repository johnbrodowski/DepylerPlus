_seen = []


def note(what):
    _seen.append(what)
    print("  loading", what)
    return len(_seen)


def total():
    return len(_seen)
