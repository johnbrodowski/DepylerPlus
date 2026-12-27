# a class kept where its type is not followed can still be named
class A:
    pass


class B:
    pass


def pick(n: int):
    return A if n > 0 else B


for n in [1, 0]:
    kind = pick(n)
    print(kind.__name__)

pairs = [(A, 1), (B, 2)]
for kind, number in pairs:
    print(kind.__name__, number)
