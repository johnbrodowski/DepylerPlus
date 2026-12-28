import json
from collections import defaultdict


def median(values):
    if not values:
        return None
    values = sorted(values)
    return values[len(values) // 2]


def fmt(value, spec="{:.2f}", dash="-"):
    return dash if value is None else spec.format(value)


LOG = """
{"kind": "plan", "shape": [64, 32], "plan": "cpu", "threads": 4, "repeats": [{"ms": 2.5, "khz": 800000}, {"ms": 3.5}], "ok": true, "bytes": 128}
{"kind": "plan", "shape": [64, 32], "plan": "gpu", "threads": null, "repeats": [{"ms": 1.25, "khz": 500000}], "shares": [{"backend": "gpu", "rows": 64}]}

{"kind": "run", "run_id": "r1", "ops": 20, "secs": 1.5}
{"kind": "plan", "shape": [8, 8], "plan": "none", "repeats": [], "skipped": "too small"}
"""


def load(text):
    plans, runs = [], []
    for line in text.split("\n"):
        line = line.strip()
        if not line:
            continue
        record = json.loads(line)
        if record.get("kind") == "plan":
            plans.append(record)
        else:
            runs.append(record)
    return plans, runs


def best(plans, name):
    found = [p for p in plans if p["plan"] == name and p["repeats"] and not p.get("skipped")]
    return min(found, key=lambda p: median([r["ms"] for r in p["repeats"]])) if found else None


def shares(plan):
    return " ".join("%s %d" % (s["backend"], s["rows"]) for s in plan.get("shares", []))


def main():
    plans, runs = load(LOG)
    by_shape = defaultdict(list)
    for plan in plans:
        by_shape[tuple(plan["shape"])].append(plan)

    order = []
    for plan in plans:
        key = tuple(plan["shape"])
        if key not in order:
            order.append(key)

    out = []
    write = out.append
    label = lambda s: "x".join(str(v) for v in s)
    mode = ", ".join("%s: >%d ops and >%ss" % (r.get("run_id", "?"), r.get("ops"), r.get("secs")) for r in runs)
    objective = runs[-1].get("objective", "energy (default)") if runs else "energy"
    write("# Sweep\n")
    write("Runs: %s (%s)\n" % (mode, objective))
    for shape in order:
        group = by_shape[shape]
        cpu, gpu = best(group, "cpu"), best(group, "gpu")
        if not cpu or not gpu:
            write("| %s | %s | missing |" % (label(shape), cpu["plan"] if cpu else "-"))
            continue
        a, b = median([r["ms"] for r in cpu["repeats"]]), median([r["ms"] for r in gpu["repeats"]])
        delta = 100.0 * (b - a) / a if a else 0.0
        write("| %s | %.2f | %s (%s) | %+.1f%% | %s |" % (label(shape), a, gpu["plan"], shares(gpu), delta, abs(delta) > 10))
    for shape in order:
        for plan in by_shape[shape]:
            per_core = defaultdict(lambda: {"ops": 0, "ms": [], "freqs": []})
            for repeat in plan["repeats"]:
                core = repeat.get("core")
                entry = per_core[core]
                entry["ops"] += 1
                entry["ms"].append(repeat["ms"])
                if repeat.get("khz"):
                    entry["freqs"].append(repeat["khz"])
            write("| %s | %s | %s | %d | %s | %s |" % (
                label(shape), plan["plan"], plan.get("threads") if plan.get("threads") is not None else "-",
                plan.get("bytes", 0), "yes" if plan.get("ok") else "NO", fmt(median([r["ms"] for r in plan["repeats"]]))))
            if not per_core:
                continue
            for core, entry in sorted(per_core.items(), key=lambda kv: (kv[0] is None, kv[0])):
                write("| %s | %d | %s | %s |" % (
                    core if core is not None else "null", entry["ops"], fmt(median(entry["ms"])),
                    fmt(median(entry["freqs"]) / 1000.0 if entry["freqs"] else None, "{:.0f}")))
    text = "\n".join(out) + "\n"
    print(text)
    print("wrote %s (%d lines)" % ("nowhere", len(out)))


def kept():
    first = []
    push = first.append
    seen = set()
    add = seen.add
    table = {"a": 1}
    look = table.get
    push(1)
    add("x")
    add("x")
    held = first
    first = [99]
    push(2)
    print(held, first, seen, look("a"), look("b"))
    print(sorted(["b", "a"], key={"a": 2, "b": 1}.get))
    sizes = {"x": 3, "y": 9, "z": 1}
    print(max(sizes, key=sizes.get), min(sizes, key=sizes.get), list(map(sizes.get, ["x", "y"])))


main()
kept()
