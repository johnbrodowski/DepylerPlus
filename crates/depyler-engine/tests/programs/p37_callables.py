class Adder:
    def __init__(self, base):
        self.base = base
        self.calls = 0

    def __call__(self, x, y=1):
        self.calls += 1
        return self.base + x + y


class Server:
    def __init__(self, name):
        self.name = name
        self.log = []

    def connect(self, host, port=6667):
        self.log.append(f"{self.name} {host}:{port}")
        return self

    __call__ = connect
    also = connect


class Loud(Adder):
    def __call__(self, x, y=1):
        return super().__call__(x, y) * 10


def apply(fn, value):
    return fn(value)


class Holder:
    def __init__(self):
        self.tool = Adder(100)


add = Adder(5)
print(add(1), add(2, y=3), add.calls)
print(add.__call__(0))
print(callable(add), callable(5))
print(apply(add, 7))
print(Loud(1)(2))
s = Server("alice")
s("localhost").also("other", 7000)
s.connect("third")
print(s.log)
print(Holder().tool(1))
adders = [Adder(0), Loud(0)]
print([a(1) for a in adders])


class Box:
    def __init__(self):
        self.item = "apple"
        self.count = 2

    def empty(self):
        del self.item

    def fill(self, item):
        self.item = item


box = Box()
print(box.item)
box.empty()
try:
    print(box.item)
except AttributeError as e:
    print("gone:", e)
try:
    box.empty()
except AttributeError as e:
    print("twice:", e)
print(hasattr(box, "item"), box.count)
box.fill("pear")
print(box.item, hasattr(box, "item"))
del box.count
try:
    box.count += 1
except AttributeError as e:
    print(e)

n = 42
name = b"bob"
print(b"msg %d" % n)
print(b"%s joined %s" % (name, b"#room"))
print(b"%05d|%-4d|%x|%X|%o|%+d" % (n, 7, 255, 255, 8, 3))
print(b"%.2f %r %c%c %%" % (3.14159, name, 65, b"z"))
print(b"%b=%i" % (b"k", True))
print(b"[%10s][%-10b]" % (name, name))
line = b":%s PRIVMSG %s :%s\r\n"
print(line % (b"a", b"b", "hi é".encode()))
try:
    print(b"%s" % "text")
except TypeError as e:
    print(e)
