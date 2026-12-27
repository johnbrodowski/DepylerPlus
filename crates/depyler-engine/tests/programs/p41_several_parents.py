# several parents: order, super(), attributes, isinstance, exceptions
class Base:
    kind = "base"
    size = 1

    def __init__(self):
        self.log = []
        self.log.append("Base")

    def who(self) -> str:
        return "Base"

    def chain(self) -> str:
        return "Base"


class Left(Base):
    size = 2

    def __init__(self):
        super().__init__()
        self.log.append("Left")

    def chain(self) -> str:
        return "Left>" + super().chain()


class Right(Base):
    kind = "right"

    def __init__(self):
        super().__init__()
        self.log.append("Right")

    def chain(self) -> str:
        return "Right>" + super().chain()

    def who(self) -> str:
        return "Right"


class Both(Left, Right):
    def __init__(self):
        super().__init__()
        self.log.append("Both")

    def chain(self) -> str:
        return "Both>" + super().chain()


def describe(item: Base) -> str:
    return item.who() + " " + item.kind + " " + str(item.size) + " " + item.chain()


for item in [Base(), Left(), Right(), Both()]:
    print(describe(item), item.log)
    print(isinstance(item, Left), isinstance(item, Right), isinstance(item, Base))
    print(type(item).__name__)

print(issubclass(Both, Right), issubclass(Both, Left), issubclass(Left, Right), issubclass(Right, Base))


class Named:
    def label(self) -> str:
        return "named " + self.name

    def describe(self) -> str:
        return "Named"


class Counted:
    total = 0

    def bump(self) -> None:
        self.count = self.count + 1

    def describe(self) -> str:
        return "Counted"


class Tag(Named, Counted):
    def __init__(self, name: str):
        self.name = name
        self.count = 0


tag = Tag("x")
tag.bump()
tag.bump()
print(tag.label(), tag.count, tag.describe(), Tag.total)


def use(c: Counted) -> None:
    c.bump()
    print("count", c.count, c.describe())


use(tag)


class LogMixin:
    def save(self) -> str:
        return "log>" + super().save()


class Store:
    def save(self) -> str:
        return "stored"


class LoggedStore(LogMixin, Store):
    pass


print(LoggedStore().save(), Store().save())


class Retryable:
    retries = 3

    def advice(self) -> str:
        return "retry " + str(self.retries)


class NetError(ConnectionError, Retryable):
    def __init__(self, host: str):
        super().__init__("cannot reach " + host)
        self.host = host


class BadKey(ValueError, KeyError):
    pass


for attempt in [1, 2]:
    try:
        if attempt == 1:
            raise NetError("example")
        raise BadKey("k")
    except NetError as e:
        print("net", e, e.host, e.advice(), isinstance(e, OSError), isinstance(e, Retryable))
    except LookupError as e:
        print("lookup", e, isinstance(e, ValueError), isinstance(e, KeyError))

try:
    raise BadKey("again")
except ValueError as e:
    print("value", repr(e), e.args)


class Greets:
    def __init__(self):
        print("Greets init")


class Plain(Exception, Greets):
    pass


p = Plain("only args")
print(p, p.args)


class Shout:
    def __str__(self) -> str:
        return "SHOUT"


class Quiet(Exception, Shout):
    pass


class Loud(Shout, Exception):
    pass


print(Quiet("q"), Loud("l"))


class Cooperative:
    def __init__(self, **options):
        super().__init__()
        self.ready = True


class A:
    def __init__(self):
        print("A")
        super().__init__()


class B:
    def __init__(self):
        print("B")
        super().__init__()


class AB(A, B):
    def __init__(self):
        print("AB")
        super().__init__()


AB()
A()
B()


class First:
    def hello(self) -> str:
        return "first"


class Second:
    def hello(self) -> str:
        return "second"


class Pick(First, Second):
    def both(self) -> str:
        return self.hello() + " " + Second.hello(self) + " " + super().hello()


def say(x: Second) -> str:
    return x.hello()


print(Pick().both(), say(Pick()), say(Second()))
