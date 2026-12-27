class A:
    count = 0

    @classmethod
    def add(cls):
        cls.count += 1


class M:
    def __init__(self):
        self.x = 1

class N(M):
    def __init__(self):
        self.y = 2

n = N()
try:
    print(n.x)
except AttributeError as e:
    print(e)

class Mix:
    def __len__(self):
        return 0

class Full(Mix):
    pass

print(bool(Full()), isinstance(Full(), Mix))
