class Shape:
    def area(self) -> float:
        raise NotImplementedError
    def describe(self) -> str:
        return f"area {self.area():.1f}"

class Square(Shape):
    def __init__(self, side: float) -> None:
        self.side = side
    def area(self) -> float:
        return self.side * self.side

class Circle(Shape):
    def __init__(self, r: float) -> None:
        self.r = r
    def area(self) -> float:
        return 3.0 * self.r * self.r

def main() -> None:
    shapes: list[Shape] = [Square(2.0), Circle(1.0)]
    for s in shapes:
        print(s.describe())

main()
