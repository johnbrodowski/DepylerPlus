# DEPYLER-ENGINE-ODYSSEUS: trying a large web application

**Tried:** 2027-01-01, [odysseus](https://github.com/odysseus-dev/odysseus) at `d559d92f`.
For the first count it was converted only. Three of its scripts were run later, on made-up
files.

## Fixed: the converter crashed on a large program

**Severity:** P1 (no message, no output)

`app.py`, `launcher.py` and `setup.py` all ended with `thread 'main' has overflowed its
stack`. `link::link` follows imports from file to file by calling itself, and ran on the
1 MB stack Windows gives a program. The rest of the conversion already had 64 MB.

| Where | Change |
|-------|--------|
| `lib.rs` `on_deep_stack` | the 64 MB worker thread, taken out of `convert` |
| `lib.rs` `convert_file` | the joining step runs on it too |

Test: `a_long_chain_of_imports_is_followed` (800 files, each importing the next). The
converter from before the fix crashes on the same input.

## How far it gets

The repository has 2,914 Python files, 2,247 of them tests. `app.py` pulls in 488 files,
about 260,000 lines.

| What | Result |
|------|--------|
| `app.py`, `launcher.py`, `setup.py` | refused, first at `dateutil.rrule` |
| The 116 files with a main block, those three included | 2 convert, and both compile |

The two are `scripts/analyze_odysseus_eval_targets.py` and
`scripts/summarize_odysseus_eval_delta.py`. Their output was not compared with Python.

To see past the first stop, a throwaway copy of the engine noted each problem and carried
on. Of the 7,533 functions in the joined `app.py`, 3,281 (44%) gave no complaint. That is
the best case: nothing was compiled, and some complaints are caused by earlier ones.

What stops `app.py`:

- **Outside libraries with no Rust version here.** About 50, mainly `fastapi` (web
  server), `sqlalchemy` (database), `pydantic` (data checking) and `httpx` (web requests).
- **`async` functions.** 1,150 of the 7,533.
- **Standard library functions.** About 400 different ones, most often from `os`,
  `urllib`, `datetime`, `asyncio` and `hashlib`.
- **How the files are joined.** `__file__` in an imported module, a module that replaces
  itself through `sys.modules`, a module used as a value, a module that runs code when a
  function imports it, and a fallback definition in `try: import ... except` (the last one
  works since, see below).

## Closest scripts, as first counted

Of 111 refused scripts that could be counted (3 took too long), half had 9 or fewer
different problems. One problem each:

| Script | Lines | Needed |
|--------|------:|-------|
| `scripts/curate_sft_trace_run.py` | 179 | `collections.Counter` |
| `scripts/filter_sft_seed_hygiene.py` | 91 | `collections.Counter` |
| `scripts/assemble_sft_clean_corpus.py` | 75 | `collections.Counter` |
| `scripts/build_sft_expansion_splits.py` | 111 | a function used as a value |

Needed by the most scripts: `os.environ.get` (33), `time.strftime` (27),
`sqlite3.connect` (25), `urllib.request.urlopen` (24), `hashlib.sha256` (23),
`subprocess.run` (18), `collections.Counter` (12, since added), `uuid.uuid4` (12).

Fixing one problem can uncover another, so these counts are the least there is to do.

## Added: `collections.Counter`

With it the first three above convert and compile, and so does
`scripts/select_sft_expansion_seeds.py`: 6 of the 116.

The first three were then run in Python and as converted Rust on made-up files, 27 command
lines in all, with good, empty and damaged input and missing options. What they print, the
files they write, the exit code and the last line of an error report agree, once the
program is called the same and apart from `json.decoder.` in front of `JSONDecodeError`,
which the converted program leaves out. The first run found one
fault: `separators` in `json.dumps` was ignored, so one output file had spaces Python does
not write. It is honoured now (test: `p68_json_separators`), and `allow_nan`, `cls` and
`skipkeys`, which were ignored too, are refused. The other three have not been run.

| Where | What |
|-------|------|
| `runtime/core.rs` `Dict` | a dict remembers while the program runs that it is a `Counter`, so it stays one wherever a dict is expected |
| `types.rs` `counter`, `may_count` | marks the counts of a type that may be a `Counter` |
| `gen/library.rs` `counter`, `count_into`, `counter_method` | `Counter(...)`, `update`, `subtract`, `most_common`, `elements`, `total`, `copy` |
| `gen/expr.rs`, `gen/stmt.rs`, `gen/builtins.rs` | `+`, `-`, `&`, `\|`, the same with `=`, and `sum()` of Counters |
| `gen/narrow.rs` | `isinstance` with `Counter`, `defaultdict` or `deque` imported under another name answered `False` |

Test: `p66_counting`, with what Python 3.12 prints.

Refused: `Counter(**names)`, a `Counter` of a value that may be `None`, `+c` and `-c`, and
`Counter.fromkeys`. Stops while running: counting items into a plain dict in a place a
`Counter` also goes.

## Found while checking it

Three reviewers compared about 160 small cases with Python. Besides faults in the new
code, now fixed and in the test, they led to these older ones:

| Fault | State |
|-------|-------|
| A function defined twice in one scope: the first was used, or the Rust did not compile | Fixed. The name is a variable that holds the latest (`model.rs` `define`). Test: `p67_defined_again` |
| `sum()` of floats whose type is only known while running: last digit | Fixed (`core.rs` `sum_value`) |
| `f.read(n)` and similar, where `n` may be `None`, stopped | Fixed (`library.rs` `maybe_int`) |
| `try: import x` counted as having worked when `x` is not there | Fixed later the same day, see [the note](DEPYLER-ENGINE-IMPORTS.md) |
| Ten smaller ones | Not fixed, listed in [the status page](../engine-status.md) |

## After `hashlib`, 2027-01-01

`scripts/build_sft_expansion_manifest.py` (162 lines) now converts and compiles. It was
run in Python and as converted Rust on made-up files, 54 command lines with good, empty and
damaged input: what it prints, the files it writes, the exit code and the last line of an
error report agree. It needed `hashlib`, `Path.parents` and `json.dumps(default=str)`; see
[the note](DEPYLER-ENGINE-HASHLIB.md). `build_sft_expansion_splits.py` and
`build_odysseus_tool_efficiency_sft_slice.py` needed the same and now convert and compile too,
so 9 of the 116 do. The first stop of the other 107:

- 44 stop in `routes/model_routes.py`, where `from core.log_safety import redact_url as
  _redact_url_for_log` is in a `try`, and `except ModuleNotFoundError` defines a function of that name.
- 7 at `os.environ.get`, 4 each at `subprocess.run`, `sqlite3.Connection` and `__file__` in an
  imported module, 3 at `time.strftime`. The rest stop at 1 or 2 scripts each.

## After the fallback definitions, 2027-01-01

The place where those 44 stopped converts now; see [the note](DEPYLER-ENGINE-FALLBACK.md).
They all stop again further on, so it is still 9 of the 116. The first stop of the other 107:

- 43 where one of the app's own files is imported inside a `try`, runs some code, and then
  reaches a library that is not there. `src/embeddings.py` is one: it sets two environment
  variables before `import numpy`. Python keeps what was done up to that point. The converter
  cannot do that yet, and used to leave it out without saying so. Now it refuses.
- 7 at `os.environ.get`, 4 each at `subprocess.run`, `sqlite3.Connection` and `__file__` in an
  imported module, 3 at `time.strftime`. The rest stop at 1 or 2 scripts each.

With those lines taken out of a copy of `src/embeddings.py`, `app.py` stops next at `__file__`
in `src/runtime_paths.py`.

## After several stops at once, 2027-01-01

What was added is in [the note](DEPYLER-ENGINE-LOADING.md). 16 of the 116 convert now, and all 16
compile. The seven new ones have not been run, so they are not compared with Python. The four
scripts that were run before still match on the same 81 command lines. The first stop of the
other 100:

- 31 at `getattr(constants, name)` in `src/agent_runtime/resources.py`, where the name changes
  while running. These pull in most of the app, so a database and web libraries come next.
- 11 at `sqlite3`, 4 at `httpx.Client`, 4 at a name in `backend/agent/evidence.py` that changes
  after it was imported, 3 at `sys.executable`. The rest stop at 1 or 2 scripts each, many at
  outside libraries.

## After the simplest stops, 2027-01-01

What was added is in [the note](DEPYLER-ENGINE-COMPUTER.md). 20 of the 116 convert now, and all 20
compile. The four new ones were run on Windows with made-up files, and match Python in the
output, exit code and every file written (the time of day and random folder names left out):

| Script | Command lines | How |
|--------|--------------:|-----|
| `agent_migration_manifest.py` | 235 | 200 of them on random input |
| `run_odysseus_cases_chunked.py` | 48 | a made-up script in place of the one it starts |
| `ajax_router_server.py` | 24 | made-up `git`, `uv`, `hf` and server, nothing downloaded |
| `verify_frontend_runtime.py` | 17 | a made-up app and web test library |

The first runs showed two faults, now fixed: the manifest stopped on any archive folder, and the
error for a program in a folder that is not there had the wrong number
([the note](DEPYLER-ENGINE-COMPUTER.md)). On Linux, `ajax_router_server.py` ends in `os.execve`,
which was not tried.

Of the other 96, 31 still stop at `getattr(constants, name)`, 11 at `sqlite3`, 4 at `httpx.Client`
and 4 at the changing name in `backend/agent/evidence.py`. The rest stop at 1 or 2 scripts each,
many at `urllib` or outside libraries.

## The other twelve, 2027-01-02

The remaining twelve converting scripts were run the same way, on Windows with made-up files,
most of them on 60 random inputs each. Output, exit code and every file written were compared:

| Script | Command lines | Match |
|--------|--------------:|------:|
| `ref_parity_audit.py` | 109 | 108 |
| `build_sft_expansion_splits.py` | 62 | 62 |
| `build_frontend.py` | 62 | 62 |
| `build_odysseus_sft_repair_manifest.py` | 62 | 62 |
| `build_odysseus_v61_app_route_web_rows.py` | 62 | 62 |
| `build_odysseus_v62_teacher_trace_web_rows.py` | 62 | 61 |
| `analyze_odysseus_eval_targets.py` | 62 | 58 |
| `summarize_odysseus_eval_delta.py` | 62 | 57 |
| `select_sft_expansion_seeds.py` | 61 | 61 |
| `build_odysseus_web_v53_repair_sft.py` | 16 | 16 |
| `build_v66_calendar_heldout_cases.py` | 14 | 14 |
| `build_odysseus_tool_efficiency_sft_slice.py` | 9 | 9 |
| **Together** | **643** | **632** |

In the 11 that differ, the input is damaged and both versions stop with an error. Ten are JSON
values of the wrong type, where Python says `'str' object has no attribute 'get'` and ours says
it expected a dict; one of those also printed a blank line less before stopping. The last is a
file in git that is not UTF-8, where Python also reports an error in a helper thread.

Left out of the comparison: the time of day, random folder names, whole numbers over 64 bits (a known
limit), and the order of `tool_seed_counts`, which changes from run to run in Python itself.

The first runs showed four faults in the converter, now fixed
([the note](DEPYLER-ENGINE-COMPUTER.md)). Still 20 of the 116 convert, and the stops of the other
96 are as above.

## Past `getattr(constants, name)`, 2027-01-02

That line converts now ([the note](DEPYLER-ENGINE-LOADING.md)), and the 31 scripts get past it.
None of them converts, so it is still 20 of 116. 20 stop next at
`__import__("src.agent_tools", ...)` in `src/tool_execution.py`, and 11 at
`from src.ai_interaction import _memory_manager`, a name that changes later, in
`src/agent_runtime/owned_resources.py`.

More fixes of this kind will not finish them. By their imports, at least 30 of the 31 load
outside libraries somewhere: `core/__init__.py` alone brings in `fastapi`, `httpx`, `sqlalchemy`,
`bcrypt`, `pyotp` and `starlette`. In a copy with these stops written differently by hand, the
next ones were a list of modules used as values and `__file__` of `src/containment.py`.

Among the scripts that need only Python's own library, the largest stop is `sqlite3`, with 8
scripts. 6 of those also use `urllib`.

## After the database, 2027-01-02

With [`sqlite3`](DEPYLER-ENGINE-SQLITE.md), 22 of 116 convert and compile, up from 20. The new ones are
`build_historical_harness_queue.py` (334 lines) and `manage_sft_fixture_state.py` (283 lines).

Both were compared with Python on made-up files and databases, some of them damaged. What they
print, the files they write and what is in the databases afterwards were compared:

| Script | Command lines | The same |
|--------|------:|------:|
| `build_historical_harness_queue.py` | 433 | 406 |
| `manage_sft_fixture_state.py` | 437 | 436 |

In the other 28, all on damaged input, both versions stop with an error, but the messages
differ, as in `'int' object has no attribute 'get'` and `expected dict, got int`. No converter fault was
found. The time of day was left out of the comparison.

One script still stops at `sqlite3`: `hv2_sqlite_contention.py` bases a class of its own on
`sqlite3.Connection`. Most of the others that used it stop next at
`urllib.request.Request`, and the rest at `cryptography`, `httpx` or one of the app's own modules.

## After web requests, 2027-01-02

With [`urllib`](DEPYLER-ENGINE-WEB.md), 30 of 116 convert and compile, up from 22. The new ones, none of which
has been run yet:

| Script | Lines |
|--------|------:|
| `integrations/claude/skills/odysseus/scripts/odysseus_api.py` | 218 |
| `integrations/codex/scripts/odysseus_api.py` | 218 |
| `build_odysseus_realistic_web_synthesis_rows.py` | 361 |
| `build_odysseus_search_teacher_edited_rows.py` | 267 |
| `build_odysseus_v54_live_gap_teacher_sft.py` | 557 |
| `build_odysseus_v55_web_synthesis_teacher_sft.py` | 519 |
| `build_odysseus_v56_broad_web_teacher_sft.py` | 551 |
| `run_odysseus_search_teacher_pipeline.py` | 665 |

The largest stops now are `__import__` in a file the script imports (20 scripts) and a module value that
changes after it was imported by name (11).

## Other compilers on the same 116 files

Compiled only, on 2027-01-01, on Ubuntu without network access. A small control program built
with each.

| Compiler | Built | Mostly stopped by |
|----------|------:|-------------------|
| Nuitka 4.4.4 (`--nofollow-imports`) | 116 | |
| Codon 0.20.9 (`build -exe`) | 0 | `from __future__` (68 files) |
| Codon, on copies without that line | 0 | no `hashlib` (15), `contextlib` (13), `sqlite3` (7), `concurrent.futures` (7) |
| Shed Skin 1.0 (`translate`, then `make`) | 0 | no `argparse` (81), `json` (10), `asyncio` (8) |

A file that failed where it is was tried again from the top folder, so that the app's own
modules could be found. By their imports, 48 of the files need only Python's standard library, 17 also
the app's own modules, and 51 outside libraries. Nuitka's builds of the three scripts above match Python on
the same 27 command lines.
