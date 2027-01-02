import argparse
import random

p = argparse.ArgumentParser()
p.add_argument("--seed", type=int, default=53)
a = p.parse_args([])
r = random.Random(a.seed)
print(r.random())
env = {"A": "1"}
env.update(B="2", A="3")
env.update({"C": "4"}, B="5")
print(env)
n: dict[str, object] = {}
n.update(x=1, y="z")
print(n)
print(tuple(dict.fromkeys(p for p, _ in [("a", 1), ("b", 2), ("a", 3)])), dict.fromkeys("aba", 0), list(dict.fromkeys([3, 1, 3])))
d = dict.fromkeys(["q", "r"])
print(d, len(d))
try:
    p.exit(3, "")
except SystemExit as e:
    print("exit", e.code)
LONG = ("a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n")


def held(names=LONG) -> int:
    return len(names) + len([n for n in names if n > "c"])


print(held(), LONG[3], LONG[-2:], LONG == tuple("abcdefghijklmn"), (1, "x", 2.5, None, 5, 6, 7, 8, 9, 10, 11, 12, 13))
