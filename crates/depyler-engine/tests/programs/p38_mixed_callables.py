class Room:
    def __init__(self):
        self.members: list = []

def join(members, name):
    members.append(name)

def run(callbacks, room):
    for cb in callbacks:
        cb(room.members, "x")

def typed(values: list[int]) -> None:
    values.append(9)

def via(fn, arg):
    fn(arg)

r = Room()
join(r.members, "direct")
print(r.members)
run([join], r)
print(r.members)
nums = [1, 2]
via(typed, nums)
print(nums)
names = {"k": [1]}
via(lambda d: d["k"].append(2), names)
print(names)
seen = {1, 2}
via(lambda s: s.add(3), seen)
print(sorted(seen))


def text(value: str) -> None:
    print(value.upper())


def number(value: int) -> None:
    print(value + 1)


def give(fn, value):
    fn(value)


give(text, "abc")
give(number, 41)
for f, v in [(text, "x"), (number, 1)]:
    f(v)
