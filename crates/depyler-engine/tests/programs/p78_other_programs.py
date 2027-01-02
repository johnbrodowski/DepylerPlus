import os
import subprocess
from pathlib import Path

SHELL = ["cmd", "/d", "/c"] if os.name == "nt" else ["sh", "-c"]


def run(*cmd, cwd=None):
    if subprocess.run([str(c) for c in cmd], cwd=cwd).returncode:
        print("failed")


def say(text: str) -> list[str]:
    return SHELL + [text]


r = subprocess.run(say("echo hi&& echo err>&2&& exit 3"), capture_output=True, text=True)
print(r.returncode, repr(r.stdout), r.stderr.strip(), len(r.args))
print(subprocess.check_output(say("echo a&& echo b"), text=True).splitlines())
print(subprocess.check_output(say("echo raw")).decode().strip().upper())
both = subprocess.run(say("echo out&& echo err>&2"), text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, check=True)
print(both.stdout.split(), both.stderr is None)
shown = "echo %QQQ%" if os.name == "nt" else "echo $QQQ"
print(subprocess.run(say(shown), env={**os.environ, "QQQ": "v"}, stdout=subprocess.PIPE, text=True).stdout.strip())
given = subprocess.run(["sort"], input="b\na\n", capture_output=True, text=True)
print(given.stdout.split())
try:
    subprocess.run(say("echo x&& exit 2"), check=True, capture_output=True, text=True)
except subprocess.CalledProcessError as e:
    print(e.returncode, e.stdout.strip(), e.cmd[-1], str(e).endswith("returned non-zero exit status 2."))
try:
    subprocess.run(["no_such_program_x", "a"])
except FileNotFoundError:
    print("missing")
try:
    both.check_returncode()
    subprocess.check_call(say("exit 4"), stdout=subprocess.DEVNULL)
except (OSError, subprocess.SubprocessError) as e:
    print(type(e).__name__)
run(*SHELL, "exit 0", cwd=Path("."))
run(*SHELL, "exit 1")
