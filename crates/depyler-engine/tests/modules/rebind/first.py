from dataclasses import dataclass


def pick():
    return "first"


def plain():
    return "plain"


limit = 3


@dataclass
class Record:
    name: str = "record"


class Loud:
    @property
    def size(self):
        print("size was read")
        return 1


loud = Loud()
unused = loud.size
if (n := limit + 1) > 1:
    print("first counted", n)
