from pathlib import Path
p = Path("a/b/c/d.txt")
print(p.parents[0], p.parents[1].name, p.parents[-1], p.parents[-4] == p.parents[0], len(p.parents))
print([x.name for x in p.parents], p.parents)
for x in p.parents:
    print(x.parent.name, end=" ")
print(Path("a/b") in p.parents, Path("z") in p.parents, p.parents[1:3], list(p.parents)[:1], p.parents[::-1][0])
for q in (Path("."), Path("x"), Path(".."), Path("/"), Path("/x/y"), Path("C:/x"), Path("")):
    print(q, len(q.parents), [str(r) for r in q.parents], bool(q.parents))
def up(path: Path, n: int) -> Path:
    return path.parents[n]
for n in (2, 3, 4, -4, -5):
    try:
        print(up(p, n))
    except IndexError as e:
        print("IndexError", e, e.args)
above = p.parents
print(above[1], [str(x) for x in reversed(above)], sorted(above)[0], next((x for x in above if x.name == "a"), None))
def root_of(start: Path):
    for folder in [start, *start.parents]:
        if folder.name == "b":
            return folder
    return None
print(root_of(p), root_of(Path("q")))
