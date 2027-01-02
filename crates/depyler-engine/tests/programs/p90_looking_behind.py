"""`(?<=...)` and `(?<!...)` in a pattern: what must, or must not, be just before."""
import re

CASES = [
    (r"(?<=a)b", "ab b cb aab"), (r"(?<!a)b", "ab b cb aab"), (r"(?<!\w)run(?!\w)", "run rerun run_ (run) run"),
    (r"(?<=^)a", "a ba\na"), (r"(?<=\n)a", "a ba\na"), (r"(?<=ab|cd)x", "abx cdx bcx"), (r"(?<=(a)(b))c", "abc bc"),
    (r"(?<=a{2})b", "ab aab aaab"), (r"(?<![ab]{2})c", "abc cc ac c"), (r"(?<=\bx)y", "xy axy"), (r"(?<=(?<!a)b)c", "abc bc bbc"),
    (r"(?<=(?=a).)b", "ab cb"), (r"(?<=)z", "zz"), (r"(?<!)z", "zz"), (r"(?<=é)日", "é日 日"), (r"(?<=\$)\d+(?:\.\d\d)?", "$5 6 $7.25 8.50"),
    (r"(?<=(?:a|b))c", "ac bc cc"), (r"(?<=x*?)a", "xa"), (r"(?<=a+)b", "aab"), (r"(?<=a|bc)d", "ad"), (r"(?<!a?)b", "b"),
]
for pattern, text in CASES:
    try:
        print(pattern, [(m.start(), m.end(), m.groups()) for m in re.finditer(pattern, text)], re.sub(pattern, "-", text))
    except re.error as e:
        print(pattern, "error", e)
print(re.findall(r"(?<=A)b", "ab AB aB", re.I), re.findall(r"(?<=^x)y", "xy\nxy", re.M), re.split(r"(?<=,)", "a,b,,c"))
print(re.fullmatch(r"ab(?<=b)", "ab") is not None, re.match(r"(?<=a)b", "b"), re.findall(rb"(?<!\w)\w+", b"ab cd-ef"))
for word in ("a.b", "read_file"):
    print(bool(re.search(rf"(?<!\w){re.escape(word)}(?!\w)", "use read_file, xa.b or aXb", re.I)))
for bad in ("(", "ab(c(d)", "a|*", "^*", "x+*", "a{2}{3}", "[z-a]", r"x[a\w-z]", r"[b-\d]", r"[\n-\t]", "(?<=a*)b"):
    try:
        re.compile(bad)
    except Exception as e:
        print(type(e).__name__, e, isinstance(e, re.error), isinstance(e, ValueError))
