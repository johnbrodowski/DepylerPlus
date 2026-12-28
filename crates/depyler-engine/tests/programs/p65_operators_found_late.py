class V:
    def __init__(self, x):
        self.x = x
    def __add__(self, o):
        return "add", self.x, o
    def __radd__(self, o):
        return "radd", self.x, o
    def __or__(self, o):
        return "or"
    def __rsub__(self, o):
        return "rsub", o
class W:
    pass
def show(a, b):
    out = []
    for f in [lambda: a + b, lambda: a - b, lambda: a | b, lambda: a ** b]:
        try:
            out.append(f())
        except TypeError as e:
            out.append(str(e))
    print(out)
def grow(a):
    a += 1
    print(a)
show(1, 2)
show(V(3), 4)
show(4, V(3))
show("s", V(3))
show(2, W())
show(W(), 2)
grow(1)
grow(V(5))
