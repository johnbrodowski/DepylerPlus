import os, re, time
from pathlib import Path
print(os.environ.get("NOPE_XYZ"), os.environ.get("NOPE_XYZ", "d").strip(), "PATH" in os.environ, "NOPE_XYZ" not in os.environ)
print(time.strftime("%Y-%m-%dT%H:%M:%SZ %j %a %A %b %B %p %I %y %U %W %w", time.gmtime(1700000000.9)))
print(time.strftime("%Y-%m-%d %H:%M:%S", time.localtime(1700000000)), time.localtime(1720000000).tm_hour)
print(len(time.strftime("%Y%m%d_%H%M%S")))
print(time.gmtime(951782400), time.gmtime(0).tm_wday)
def pick(key: str) -> str:
    return os.environ.get(key) or "none"
print(pick("NOPE_XYZ"))
os.environ["AAA_XYZ"] = "5"
print(os.environ["AAA_XYZ"], os.getenv("AAA_XYZ"), os.environ.setdefault("AAA_XYZ", "6"), os.environ.setdefault("BBB_XYZ", "7"))
env = {**os.environ, "CCC": "1"}
env["AAA_XYZ"] = "changed"
other = dict(os.environ)
other.pop("AAA_XYZ")
third = os.environ.copy()
third.update({"AAA_XYZ": "q"})
print(env["CCC"], env["AAA_XYZ"], os.environ["AAA_XYZ"], "AAA_XYZ" in other, third["AAA_XYZ"])
print([k for k in os.environ if k.endswith("_XYZ")], sorted(k for k, v in os.environ.items() if k.endswith("_XYZ") and v))
print(os.environ.pop("BBB_XYZ"), os.environ.pop("BBB_XYZ", None), os.environ.pop("BBB_XYZ", "gone"))
del os.environ["AAA_XYZ"]
try:
    print(os.environ["AAA_XYZ"])
except KeyError as e:
    print("KeyError", e)
try:
    os.environ[""] = "x"
except ValueError as e:
    print("ValueError", e)
n = int(os.environ.get("N_XYZ", "24")) + 1
print(n)
print(re.escape("a.b c-d/e_f[1]#\n"))
m = re.search(r"(a)|(b)", "xxb")
if m:
    print(m.group(m.lastindex) if m.lastindex else m.group(0), m.lastindex)
print(Path("a/b").is_absolute(), Path(os.path.expanduser("~")).is_absolute(), os.path.expanduser("x~"))
print(Path("~").expanduser() == Path(os.path.expanduser("~")))
