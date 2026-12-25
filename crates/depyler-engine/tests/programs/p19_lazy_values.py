from dataclasses import dataclass


@dataclass
class Item:
    name: str
    price: float
    tags: list


class Cart:
    def __init__(self):
        self.items = []
        self.rate = 1.1

    def add(self, item):
        self.items.append(item)
        return self

    def taxed(self):
        return (i.price * self.rate for i in self.items)

    def names(self):
        return map(self.label, self.items)

    def label(self, item):
        return item.name.upper()


def total(values):
    return sum(values)


cart = Cart().add(Item("apple", 1.0, ["a"])).add(Item("pear", 2.0, []))
prices = cart.taxed()
print(f"{total(prices):.2f}", len(list(prices)))
print(list(cart.names()))
print(", ".join(map(str, [1, 2, 3])))
line = "3 4 5"
nums = map(int, line.split())
print(sum(nums), sum(nums))
words = map(str.strip, [" a ", "b "])
print(list(words))
a, b = map(int, "7 8".split())
print(a + b)
gens = []
for k in range(3):
    gens.append((k + j for j in range(2)))
print([list(g) for g in gens])
limit = 2
small = (v for v in [1, 2, 3, 4] if v <= limit)
limit = 3
print(list(small))
print(max(x * x for x in [3, -5, 2]), sorted(x % 3 for x in range(6)), any(w for w in ["", "x"]))
print(dict(zip("ab", map(len, ["xx", "yyy"]))))
for i, w in enumerate(map(str.upper, ["q", "r"]), 1):
    print(i, w)
for p, q in zip((n * 2 for n in range(3)), range(3)):
    print(p, q)
best = max(map(lambda i: i.price, cart.items))
print(best, list(filter(lambda i: i.tags, cart.items))[0].name)


def chunks(data):
    for row in data:
        yield (c for c in row)


for group in chunks(["ab", "cd"]):
    print("".join(group))
