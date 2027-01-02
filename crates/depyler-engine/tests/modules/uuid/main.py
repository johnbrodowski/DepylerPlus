import os
import tempfile
import uuid
from pathlib import Path

a, b = uuid.uuid4(), uuid.uuid4()
print(a == b, len(a.hex), a.version, len(str(a)), str(a)[14], a.hex[:6] == str(a)[:6])
print(uuid.uuid5(uuid.NAMESPACE_URL, "https://example.com/é"), uuid.uuid3(uuid.NAMESPACE_DNS, "x"))
c = uuid.UUID("{6BA7B810-9dad-11d1-80b4-00c04fd430c8}")
print(c, repr(c), c.urn, c == uuid.NAMESPACE_DNS, c.version, {c: 1}[uuid.NAMESPACE_DNS], c < uuid.NAMESPACE_URL, c.bytes)
try:
    uuid.UUID("nope")
except ValueError as e:
    print(e)
print(len(os.urandom(7)), type(os.urandom(0)), os.urandom(16) != os.urandom(16))
try:
    os.urandom(-1)
except ValueError as e:
    print(e)
with tempfile.NamedTemporaryFile("w", encoding="utf-8", dir=Path("."), prefix="pre_", suffix=".txt", delete=False) as handle:
    handle.write("line é\n")
    temp = Path(handle.name)
print(temp.is_absolute(), temp.name.startswith("pre_"), temp.suffix, temp.read_text(encoding="utf-8"), temp.exists())
temp.replace("final.txt")
print(Path("final.txt").exists(), temp.exists())
os.remove("final.txt")
with tempfile.NamedTemporaryFile() as f:
    f.write(b"abc")
    f.seek(0)
    print(f.read(), os.path.exists(f.name))
    name = f.name
print(os.path.exists(name))
g = tempfile.NamedTemporaryFile("wb", suffix=".bin")
g.write(b"1")
print(os.path.exists(g.name))
g.close()
print(os.path.exists(g.name))
