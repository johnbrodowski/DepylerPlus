# one attribute that reaches an object from two parents is one attribute
from dataclasses import dataclass


class Reader:
    def read(self) -> str:
        return "read " + self.name

    def rename(self, name: str):
        self.name = name


class Writer:
    def __init__(self):
        self.name = "writer"
        self.lines = []

    def write(self, text: str):
        self.lines.append(self.name + ": " + text)


class File(Reader, Writer):
    pass


f = File()
f.write("one")
f.rename("file")
f.write("two")
print(f.read(), f.lines)

r = Reader()
try:
    print(r.read())
except AttributeError as e:
    print(e)
r.rename("late")
print(r.read())


@dataclass
class Stamp:
    at: int = 0


@dataclass
class Owner:
    who: str = "me"


@dataclass
class Record(Owner, Stamp):
    text: str = ""


print(Record("you", 3, "hi"), Record())


class Greeter:
    def greet(self) -> str:
        return "hello from " + type(self).__name__

    def both(self) -> str:
        return self.greet() + " / " + self.extra()


class Extra:
    def extra(self) -> str:
        return "extra"


class Full(Greeter, Extra):
    def greet(self) -> str:
        return "full: " + super().greet()


items = [Full()]
for item in items:
    print(item.both())
