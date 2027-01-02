# The names before the one that is not there are imported all the same

try:
    from json import dumps, nothing
except ImportError:
    nothing = None
print(dumps([1, 2]), nothing)

# a handler may see to some of them itself
try:
    from math import pi, floor, nowhere
except ImportError:
    pi = 3.0
print(pi, floor(2.5))


def area(r: float) -> float:
    try:
        from math import tau, missing_name
    except ImportError:
        return round(tau * r * r / 2, 3)
    return missing_name


print(area(2.0))
