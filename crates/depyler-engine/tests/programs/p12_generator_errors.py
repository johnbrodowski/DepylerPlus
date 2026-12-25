def checked(items):
    for item in items:
        if item < 0:
            raise ValueError("negative: " + str(item))
        yield item * 2


def total(items):
    result = 0
    for value in checked(items):
        result += value
        print("partial", result)
    return result


print(total([1, 2]))
try:
    total([3, -1, 4])
except ValueError as e:
    print("caught", e)
try:
    print(list(checked([1, -2])))
except ValueError as e:
    print("caught", e)
print(sum(checked([1, 2, 3])), sorted(checked([3, 1])), max(checked([5])))


class Tree:
    def __init__(self, value, left=None, right=None):
        self.value = value
        self.left = left
        self.right = right

    def walk(self):
        if self.left:
            yield from self.left.walk()
        yield self.value
        if self.right:
            yield from self.right.walk()

    def __iter__(self):
        yield from self.walk()


root = Tree(2, Tree(1), Tree(4, Tree(3)))
print(list(root.walk()))
for v in root:
    print(v, end=" ")
print()


def make(prefix):
    def names(k):
        for i in range(k):
            yield f"{prefix}{i}"

    return ", ".join(names(2)) + "; " + ", ".join(names(3))


print(make("item"))


def early(flag):
    yield 1
    if flag:
        return
    yield 2


print(list(early(True)), list(early(False)))
