from collections import deque


def clamp(total):
    return max(0.0, total - 5.0)


print(clamp(12.5), clamp(1.0), max(-1.0, -2.0), min(2.5, 1.0), abs(-4.0), 2 ** -1, round(-2.5), int(-3.7))
print(-4.0 // 3, 7.5 % -2, pow(2.0, 3))

x = ()
print(x, [()], len(x), x == ())
pairs = [(), (1,), (1, 2)]
print(pairs)

d = deque([1, 2], maxlen=3)
d.append(3)
d.append(4)
print(d, deque(), deque([5], maxlen=0))

a = [1, 2, 3, 4, 5, 6, 7]
del a[-2:]
print(a)
del a[::2]
print(a)


class Temp:
    def __init__(self, d):
        self.d = d

    def __str__(self):
        return f"Temp({self.d})"

    def __format__(self, spec):
        return format(self.d, spec) + "C"


print(f"{Temp(3.14159):.1f}", Temp(1.0), format(Temp(2.0), ".3f"))


def outer():
    try:
        raise KeyError("k")
    except KeyError as e:
        raise RuntimeError("wrapped") from e


try:
    outer()
except RuntimeError as e:
    print(e, "|", e.__cause__, "|", repr(e.__cause__))

try:
    raise ValueError("plain")
except ValueError as e:
    print(e.__cause__)
