# What runs for a name goes by the class of the object, not by the type a
# variable is declared with


class Root:
    @staticmethod
    def tag(n):
        return "root%d" % n

    def viaself(self):
        f = self.tag
        return self.tag(1) + " " + f(2)


class Sub(Root):
    @staticmethod
    def tag(n):
        return "sub%d" % n


class Deeper(Sub):
    pass


def show(r: Root):
    print(r.tag(3), r.viaself())


class Right(Root):
    def up(self):
        return super().tag(4)

    @staticmethod
    def tag(n):
        return "right%d" % n


class Left(Root):
    def up(self):
        return super().tag(5) + "/" + self.tag(6)


class Both(Left, Right):
    pass


class Loud:
    def __init__(self):
        print("made")

    @staticmethod
    def twice(n):
        return n * 2

    @classmethod
    def what(cls):
        return "loud"


class HasValue:
    limit = 1

    def get(self):
        return self.limit


class SetsIt:
    def __init__(self):
        self.limit = 2


class Mixed(HasValue, SetsIt):
    def change(self):
        self.limit = 7


for item in [Root(), Sub(), Deeper(), Right()]:
    show(item)
print(Root.tag(8), Sub.tag(8), Deeper.tag(8))
print(Left().up(), Both().up())
print(Loud().twice(2), Loud().what())

things: list[HasValue] = [HasValue(), Mixed()]
for thing in things:
    print(thing.limit, thing.get())
m = Mixed()
m.change()
print(m.limit, m.get(), Mixed.limit, HasValue.limit, Mixed().limit)
