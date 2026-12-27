class Clock:
    def __init__(self):
        self.ticks, self.deadline, self.soft = 0, 1 << 63, 1 << 63
        self.limit = 1 << 62

    def start(self, now):
        self.deadline = now + 1.5
        self.soft = now + 0.5


def shifted(value, count):
    try:
        return str(value << count) + " " + str(value >> count)
    except ValueError as error:
        return "ValueError: " + str(error)


clock = Clock()
print(clock.ticks, 100.0 > clock.deadline, 100.0 < clock.soft, clock.limit)
clock.start(2.0)
print(clock.deadline, clock.soft)

for value, count in [(1, 0), (1, 62), (-1, 63), (5, 3), (0, 200), (7, -1)]:
    print(value, count, shifted(value, count))

big = 1 << 40
print(big >> 64, -big >> 100, big >> 40, big >> 63)

flags = 1
flags <<= 5
flags >>= 2
print(flags)

mixed = [1, "two", 6]
print(mixed[0] << 4, mixed[2] >> 1)

print(int(2.0 ** 62), int(-(2.0 ** 63)), int(9.0e18))


from enum import Enum


class Perm(Enum):
    READ = 1 << 0
    WRITE = 1 << 1
    BOTH = (1 << 2) - 1


for perm in Perm:
    print(perm.name, perm.value)

for index, item in enumerate(["a", "b"], 1 << 4):
    print(index, item)

top = (1 << 63) - 1
print(top, -(1 << 63))


def mask(value: int, count: int, keep: int) -> None:
    print((value << count) & 0xFFFFFFFFFFFF, keep & (value << count), (value << count) & -16 if count < 20 else "-")


mask(123456789, 40, 255)
mask(5, 70, 255)
mask(-7, 3, 1023)


def bits(a: int, b: int, c: int) -> None:
    print((a | b) & c, (a ^ b) & c, (a & b) >> 2, a & (b | c), (a + b) >> 1, a | b ^ c)


bits(12, 10, 6)

share: float = (1 << 64) + 1 - (1 << 64)
gap: float = (2 ** 64 - 1) - (2 ** 64 - 2)
print(share > 0.5, gap > 0.5)


def mask_first(m: int, n: int) -> None:
    print(255 & (m << n), m & (n << m))


mask_first(3, 4)
big = 1 << 30 > 0
print(~(1 << 30) * 4, int(1 << 30) * 4, (1 << 30 if big else 0) * 4, (1 << 30 or 5) * 4)
print((1 << 30) // 3, (1 << 30) % 7, 2 ** (1 << 3))

limit: float = 1 << 63
print(limit > 1.0)
print((-1 << 3) ** -2, (-(1 << 3)) ** -2)
