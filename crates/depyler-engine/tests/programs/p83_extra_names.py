"""`**extra` whose dict is put into one that JSON values go into"""
import json


def check(doc):
    problems = []
    for i, row in enumerate(doc.get("rows")):
        if row.get("direction") not in ("up", "down", None):
            problems.append("%d: direction %r is unknown" % (i, row.get("direction")))
    return problems


def main():
    def row(op="add", shape="2x2", **extra):
        item = {"op": op, "detail": "made here"}
        if shape is not None:
            item["shape"] = shape
        item.update(extra)
        return item

    rows = [row(), row(op="move", direction="sideways", size=3), row(shape=None, direction="up", op="last")]
    doc = {"rows": rows, "count": len(rows)}
    print(check(doc))
    print(json.dumps(doc, sort_keys=True))
    again = json.loads(json.dumps(doc))
    again["rows"].append(row(size=None, parts=[1, 2], share=0.5))
    print(again["rows"][-1])
    print(row(op="x", op2="y"))


def count(*names, **extra):
    extra["total"] = len(names) + len(extra)
    return sorted(extra.items(), key=lambda pair: pair[0])


main()
print(count("a", "b", c=1, d=2))
