import atexit
from abc import ABC, abstractmethod


class Conn:
    def __init__(self):
        self.open = True

    def __del__(self):
        self.open = False


class Holder:
    def __init__(self):
        self.v = 2

    def __get__(self, obj, owner=None):
        return self.v

    def __set_name__(self, owner, name):
        self.name = name


class Frozen:
    def __setattr__(self, k, v):
        raise AttributeError(k)

    def hello(self):
        return "hi"


class Cfg:
    def __init__(self):
        self.a = 1

    def __getattr__(self, name):
        return 0


class Loud:
    def __instancecheck__(self, other):
        return True

    def __del__(self):
        print("never made")


class Vec:
    def __init__(self, x):
        self.x = x

    def __add__(self, o):
        return Vec(self.x + o.x)

    def __iadd__(self, o):
        self.x += o.x
        return self


class Base(ABC):
    @abstractmethod
    def run(self):
        ...

    @abstractmethod
    def halt(self):
        ...


class Good(Base):
    def run(self):
        return 1

    def halt(self):
        return 2


def make(broken):
    if broken:
        return Base()
    return Good()


class Guard:
    def __enter__(self):
        return self

    def __exit__(self, exc_type, exc, tb):
        print("exit", exc_type is None, exc is None)
        return False


class Star:
    def __exit__(self, *args):
        return False


class Marker:
    pass


def divide(x):
    try:
        return 10 // x
    except ZeroDivisionError:
        return -1
    except Marker:
        return -2


def guarded(x):
    try:
        return 10 // x
    except Marker:
        return -2


state = {"n": 0}


@atexit.register
def cleanup(tag="cleanup"):
    print(tag)


REG = []


def register(f):
    REG.append(1)
    return f


def route(path):
    def deco(f):
        return f

    return deco


@register
def add(a, b=2):
    return a + b


@route("/x")
def index(name="n"):
    return "hello " + name


c = Conn()
print(c.open, Holder().v, Frozen().hello(), Cfg().a, isinstance(1, Loud))
print((Vec(1) + Vec(2)).x)
a = Vec(1)
b = a
a += Vec(5)
print(a.x, b.x)
items = [Vec(0)]
items[0] += Vec(3)
print(items[0].x)
print(make(False).run())
try:
    make(True)
except TypeError as e:
    print(e)
g = Guard()
g.__enter__()
g.__exit__(None, None, None)
with Guard():
    print("body")
print(Star().__exit__())
print(divide(2), divide(0), guarded(5))
try:
    guarded(0)
except TypeError as e:
    print(e)
print(add(1), add(a=3, b=4), index(), index(name="bob"), len(REG))
