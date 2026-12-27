"""Modules that use the same names."""
from shop import stock, till
from shop.stock import Item, describe as stock_describe
import shop.till
from tools import *
import tools.extra as extra

Error = "not a class here"


def describe(x):
    return f"main {x}"


apple = Item("apple", 3)
print(describe(apple.name))
print(stock_describe(apple))
print(till.describe(apple))
print(shop.till.total([apple, stock.Item("pear", 4)]))
print(stock.count, till.count)
stock.add()
stock.add()
print(stock.count, till.count, stock.current())
print(Error, limit(), extra.limit())
for module_error, call in ((stock.Error, stock.fail), (till.Error, till.fail)):
    try:
        call()
    except stock.Error as e:
        print("stock", type(e).__name__, e, isinstance(e, till.Error))
    except till.Error as e:
        print("till", type(e).__name__, repr(e))
print(apple.__class__.__name__, stock.describe.__name__ if False else "ok")
print(stock.REGISTRY, till.who(), __name__)
print(shout("hi"))
