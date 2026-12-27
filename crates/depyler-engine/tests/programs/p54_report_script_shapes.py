import json

STEP = 2
SEEN = []
REQUIRED = {"b", "a"}


def add(x, step=STEP, seen=SEEN):
    seen.append(x)
    return x + step


def check(name, required=REQUIRED):
    return (name in required, sorted(required))


class Box:
    def size(self, n=STEP):
        return n


def lookup(doc):
    by_index = {}
    for device in doc.get("inventory"):
        if not isinstance(device, dict):
            continue
        by_index[device.get("index")] = device
    for row in doc.get("rows"):
        found = by_index.get(row) if isinstance(row, int) else None
        if not isinstance(row, int):
            print("not a number")
        elif found is None:
            print("missing")
        else:
            cpu = found.get("cpu")
            print(cpu, found.get("cpu") == True)


def never_called(doc):
    by_index = {}
    for device in doc.get("inventory"):
        by_index[device.get("index")] = device
    for row in doc.get("rows"):
        found = by_index.get(row) if isinstance(row, int) else None
        if found is None:
            print("missing")
        else:
            cpu = found.get("cpu")
            print(cpu)


print(add(1), add(2), SEEN, check("a"), Box().size())
REQUIRED.add("c")
STEP = 9
print(add(3), check("c"), check("z", {"z"}), Box().size(), STEP)

lookup(json.loads('{"inventory": [{"index": 1, "cpu": true}, 5], "rows": [1, 2, "x"]}'))

s = {"a": 1, "b": "two"}
print("%d %d %d %d %d %d %d %d %d" % (1, 2, 3, 4, 5, 6, 7, 8, 9))
print("%s %s %s %s %s %s %s %s %s %r %d" % (s["a"], s["b"], 3, 4.5, None, True, [1], (2,), "x", "y", 11))
print("%d %d %d %d %d %d %d %d %d %d %d %d %d %s" % (1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, "end"))

row = {"skipped": "yes", "ok": None, "n": 1}
other = {"flag": True, "n": 2}
print(json.dumps([dict(row, device="d", index=1), dict(other, device="e", flag=False)]))
base = json.loads('{"k": 1}')
more = dict(base, j="v")
more["n"] = None
print(more, base, len(more))


def change(doc):
    doc["results"][0].update(device="ref", cpu=False, n=doc["results"][0]["n"] + 1, skipped=None)
    print(doc)
    doc["results"][0].update({"n": 9}, extra=[1])
    doc["results"][0].update()
    print(doc)


change(json.loads('{"results": [{"cpu": true, "n": 1}]}'))
