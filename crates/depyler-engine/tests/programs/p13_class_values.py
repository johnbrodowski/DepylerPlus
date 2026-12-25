class Account:
    rate = 1
    count = 0
    log = []

    def __init__(self, name):
        self.name = name
        Account.count += 1

    def bonus(self):
        return self.rate * 100

    def note(self, what):
        self.log.append(self.name + " " + what)


class Savings(Account):
    rate = 3


class Gold(Savings):
    rate = 5


a = Account("a")
s = Savings("s")
g = Gold("g")
for x in [a, s, g]:
    print(x.name, x.rate, x.bonus(), hasattr(x, "rate"), getattr(x, "rate", 7))
    x.note("seen")
print(Account.count, Account.rate, Savings.rate, a.log)

s.rate = 9
print(a.rate, s.rate, s.bonus(), a.bonus(), Savings("t").rate)


class Counter:
    total = 0

    def add(self):
        self.total += 1
        return self.total


c = Counter()
d = Counter()
print(c.add(), c.add(), d.total, Counter.total, d.add())
