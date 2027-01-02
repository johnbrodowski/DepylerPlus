import random


def draw(rng: random.Random, n: int) -> list[float]:
    return [rng.random() for _ in range(n)]


r = random.Random(42)
print(draw(r, 3), r.randint(1, 6), r.randrange(100), r.randrange(5, 50, 7), r.choice(["a", "b", "c"]), r.uniform(1, 2), r.getrandbits(40), r.gauss(0, 1), r.gauss(5, 2))
items = list(range(30))
r.shuffle(items)
print(items, r.sample(items, 4), r.sample(range(1000), 12), r.choices("abc", k=5), r.choices([1, 2, 3], weights=[1, 5, 1], k=6))
for word in ("text", ""):
    random.seed(word)
    print(word, random.random(), random.randint(1, 1000))
for seed in (0, -7, 2**33 + 5):
    random.seed(seed)
    print(seed, random.random(), random.randint(1, 1000), random.choice([1, 2, 3]))
try:
    r.randrange(0)
except ValueError as e:
    print(e)
try:
    r.sample([1], 2)
except ValueError as e:
    print(e)
try:
    r.choice([])
except IndexError as e:
    print(e)
