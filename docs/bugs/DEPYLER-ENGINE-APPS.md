# DEPYLER-ENGINE-APPS: making real programs convert, one at a time

Contract: `.pmat-work/DEPYLER-ENGINE-APPS/contract.json`.
Test: `crates/depyler-engine/tests/programs/p54_report_script_shapes.py`.

## Program 1: a JSON document validator (standard library only)

It converted, and the Rust had 24 compile errors, from four causes.

| Cause | Root | Fix |
|---|---|---|
| `def f(x, required=REQUIRED)` named a module value that was not in scope at the call | A name as a default was written out again at each call | A default that names a module variable is now kept from where the function is defined, as Python does (`call.rs`, `plain_default`). Module-level functions and class methods only |
| A value checked for `None` was then treated as always `None`, and the method called on it was dropped | A type "none or unknown" survived into the last pass, and the unknown part made the call disappear | `narrow.rs`, `narrowed`: "none or anything" is read as anything |
| `%` with nine values | Tuples were supported up to eight | Up to twelve in `runtime/core.rs`; a longer `%` argument list is written as a list of values |
| `dict(mapping, name=value)` | The added key was always a plain string | It is converted to the dictionary's key type (`builtins.rs`) |

The first fix also corrects an older silent difference: a default naming a
module variable that was rebound later used the new value.

A first fix for the second cause, in `Types::see`, was far too broad: it broke
four test programs and the `sunfish` build. It was withdrawn.

Running its self-test beside Python's then showed a fifth fault: it built, and
stopped at run time on `update(name=value)` called on a dictionary whose type is
only known while running. Fixed in `runtime/core.rs` (`call_kw`), with `update()`
given nothing. With that, the self-test prints what Python prints. Reading a
document from a file, and the summary line after it, were not run.

## Not fixed

- A function inside a function whose default names a module variable is as it
  was: it can fail to build.
- `update(name=value)` on a dictionary with a known type is refused.
- A tuple of more than twelve values, other than as a `%` argument, does not build.
