class Base:
    greeting = "hello"
    limit: int = 10

    def show(self):
        return f"{self.greeting} {self.limit}"


class Loud(Base):
    greeting = "HELLO"


class Quiet(Loud):
    limit = 1


items = [Base(), Loud(), Quiet()]
for item in items:
    print(item.show(), item.greeting)
items[1].limit = 99
print([i.show() for i in items])
