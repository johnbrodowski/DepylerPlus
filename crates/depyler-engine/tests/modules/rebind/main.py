from first import pick, limit, plain
import first


def wrap(inner):
    return lambda: "<" + inner() + ">"


name = "main"
n = 0
print(pick())
from second import pick
print(pick())
plain = wrap(plain)
print(plain())
print(limit)
limit = limit + 1
print(limit, first.limit)
record = first.Record()
print(record, record.name, name, n)
