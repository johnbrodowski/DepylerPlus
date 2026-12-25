class Shape:
    def describe(self):
        return f"{self.name} area {self.area():.2f} {self.kind}"

    def scaled(self, k):
        return self.grow(k) * 2


class Sq(Shape):
    name = "square"

    def __init__(self, side):
        self.side = side
        self.kind = "flat"

    def area(self):
        return self.side * self.side * 1.0

    def grow(self, k):
        return self.side * k


class Circle(Shape):
    def __init__(self, r):
        self.name = "circle"
        self.r = r
        self.kind = "round"

    def area(self):
        return 3.14159 * self.r ** 2

    def grow(self, k):
        return self.r * k * 3


shapes = [Sq(2), Circle(1)]
for s in shapes:
    print(s.describe(), s.scaled(3))
print(sum(s.area() for s in shapes))
try:
    Shape().scaled(1)
except AttributeError as e:
    print(e)
