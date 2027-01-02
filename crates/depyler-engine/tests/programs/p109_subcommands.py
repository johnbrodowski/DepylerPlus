import argparse
import sys


def make():
    p = argparse.ArgumentParser(prog="tool", description="Does things.")
    p.add_argument("-v", "--verbose", action="store_true", help="say more")
    p.add_argument("--level", type=int, default=3)
    sub = p.add_subparsers(dest="cmd", required=True)
    sub.add_parser("status")
    seed = sub.add_parser("seed", help="plant the seeds that were asked for, all of them, every last one in the list", aliases=["s", "sd"], description="Seeds.")
    seed.add_argument("--targets", default="all", help="which (%(default)s)")
    seed.add_argument("--dry-run", action="store_true")
    run = sub.add_parser("run-a-very-long-command-name", help="run it")
    run.add_argument("plan")
    run.add_argument("more", nargs="*")
    run.add_argument("--limit", type=int, default=4)
    run.set_defaults(mode="fast", limit=9)
    return p


def other():
    p = argparse.ArgumentParser(prog="two")
    p.add_argument("first")
    sub = p.add_subparsers(title="the commands", description="What it can do.", help="pick one", metavar="CMD")
    a = sub.add_parser("a", help="letter a")
    a.add_argument("n", type=int, choices=[1, 2])
    a.set_defaults(kind="A")
    sub.add_parser("b")
    return p


def third():
    p = argparse.ArgumentParser(prog="three")
    p.add_subparsers(required=True).add_parser("only")
    return p


def attempt(p, args):
    print("$", args)
    try:
        print(sorted(vars(p.parse_args(args)).items(), key=lambda kv: kv[0]))
    except SystemExit as e:
        print("exit", e.code)
    sys.stdout.flush()


for args in (
    ["status"], ["-v", "seed"], ["seed", "--targets", "x", "--dry-run"], ["s"], ["sd", "--dry"], [], ["nope"], ["-h"], ["seed", "-h"],
    ["run-a-very-long-command-name"], ["run-a-very-long-command-name", "p", "q", "r", "--limit", "2"], ["run-a-very-long-command-name", "p", "--what"],
    ["status", "extra"], ["status", "--level", "4"], ["--level", "4", "status"], ["--level", "x", "status"], ["seed", "--", "x"], ["--", "status"], ["status", "-v"],
    ["run-a-very-long-command-name", "--", "p", "-q"],
):
    attempt(make(), args)
for args in (["f"], ["f", "a", "1"], ["f", "a", "3"], ["f", "b"], ["-h"], ["f", "c"], ["f", "a", "-h"], []):
    attempt(other(), args)
for args in ([], ["only"], ["x"], ["-h"]):
    attempt(third(), args)
print(make().format_usage())
try:
    q = make()
    q.add_subparsers()
except argparse.ArgumentError as e:
    print(e)
for name in ("status", "sd"):
    w = argparse.ArgumentParser(prog="w")
    ws = w.add_subparsers(dest="cmd")
    ws.add_parser("seed", aliases=["sd"])
    try:
        ws.add_parser("new", aliases=[name])
        ws.add_parser("seed")
    except argparse.ArgumentError as e:
        print(e)
