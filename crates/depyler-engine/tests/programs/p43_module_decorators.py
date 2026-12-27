# decorators at module level: functions and objects, run when the def runs
def announce(func):
    print("registering")
    return func


def shout(func):
    def inner():
        print("before")
        return func()

    return inner


class Scope:
    def __init__(self, label: str):
        self.label = label

    def __enter__(self):
        print("in", self.label)
        return self

    def __exit__(self, exc_type, exc, tb):
        print("out", self.label)

    def __call__(self, func):
        def inner():
            with self:
                return func()

        return inner

    def make(self):
        def again():
            return self.label

        return again


@announce
def a():
    return 1


@shout
def b():
    return 2


@Scope("tagged")
def c():
    print("running")
    return 3


print("start")
print(a(), b(), c())
print(c())
print(Scope("kept").make()())
