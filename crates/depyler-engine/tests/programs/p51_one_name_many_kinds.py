class Shape:
    sides = 0

    def name(self):
        return "shape"

    def describe(self):
        return self.name() + " " + str(self.sides)


class Sq(Shape):
    sides = 4

    @staticmethod
    def name():
        return "square"


class Dot(Shape):
    def name(self):
        return "dot"


class Label:
    @property
    def label(self):
        return "base"


class Fixed(Label):
    label = "fixed"


class Plain:
    label = "plain"


class Calc(Plain):
    @property
    def label(self):
        return "calc"


class Limit:
    def limit(self):
        return 10


class Other(Limit):
    limit = 5


class Sized:
    def __init__(self):
        self.size = 1


class Scaled(Sized):
    def __init__(self):
        self._n = 4

    @property
    def size(self):
        return self._n

    @size.setter
    def size(self, v):
        self._n = v * 10


def grow(s: Sized):
    s.size = 7
    return s.size


class Job:
    def __init__(self):
        self.done = False

    def total(self):
        return 3


class Counted(Job):
    def __init__(self):
        super().__init__()
        self.total = 7


class Worker:
    def stop(self):
        self.stop = True


class Cell:
    def __init__(self, n):
        self.name = n

    def show(self):
        print(self.name)


class Named(Cell):
    def name(self):
        return "never"


class Hello:
    def hello(self):
        return "method"


def mine():
    return "mine"


class Animal:
    sound = "..."
    total = 0

    def speak(self):
        return self.sound

    @classmethod
    def bump(cls):
        cls.total += 1
        return cls.total


class Dog(Animal):
    pass


class Puppy(Dog):
    pass


for s in [Shape(), Sq(), Dot()]:
    print(s.describe())
print(Fixed().label, Calc().label, Limit().limit(), Other().limit)
print(grow(Sized()), grow(Scaled()))
job = Counted()
print(job.total, job.done, Job().total())
w = Worker()
w.stop()
print(w.stop)
try:
    w.stop()
except TypeError as e:
    print(e)
Named("x").show()
one = Hello()
two = Hello()
two.hello = mine
print(one.hello(), two.hello())
print(Animal.sound, Dog.sound, Puppy().speak())
Dog.sound = "woof"
print(Animal.sound, Dog.sound, Puppy.sound, Animal().speak(), Puppy().speak())
Animal.sound = "hm"
x: Animal = Puppy()
print(Animal.sound, Dog.sound, x.sound, x.speak())
print(Puppy.bump(), Puppy.bump(), Puppy.total, Dog.total, Animal.bump())


class Runner:
    def go(self):
        return "go"


class Numbered(Runner):
    go = 5


def take(r: Runner):
    g = r.go
    return g()


print(take(Runner()), Numbered().go)
