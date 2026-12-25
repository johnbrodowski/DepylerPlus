from dataclasses import dataclass


@dataclass
class Task:
    owner: str = None
    title: str = "x"


def add(owner=None):
    return Task(owner)


print(add("ann").owner)
print(add().owner, add())


class Temp:
    def __init__(self, deg):
        self.deg = deg

    def __format__(self, spec):
        return f"{self.deg:.1f} deg{spec}"


class Hot(Temp):
    pass


t = Temp(21.5)
print(f"{t} {t:x} {Hot(40.0)}")


class A:
    @property
    def label(self):
        return "a"


class B(A):
    @property
    def label(self):
        return "b+" + super().label


print(B().label)
