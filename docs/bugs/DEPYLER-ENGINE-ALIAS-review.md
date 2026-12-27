# DEPYLER-ENGINE-ALIAS: changes lost on containers passed through unknown types

## The bug

A typed list passed where the type is unknown was copied, so a change made
through the copy never reached the original. No error was shown.

```python
def add(box): box.append(2)
table = {"a": add}
items = [1]
table["a"](items)
print(items)        # Python: [1, 2]   converted: [1]
```

## The fix

Containers that may be the same object are given one element type at
conversion time, and the support code no longer rebuilds a container that
something else still holds (it stops with a message instead).

## Faults the review found in the first fix, and their state after repair

| Fault | Now |
|---|---|
| Whole numbers printed as decimals (`1` became `1.0`) in int containers that met float ones | Same as Python |
| Converter crashed (stack overflow) on nested or recursive containers | Same as Python |
| Formatting a slice slowed the whole list (up to 3.9x) | Fixed |
| Own exception classes had empty `args` | Same as Python |
| Changing a dict or set while looping over it raised nothing | Same as Python |
| `iter()` of a list did not see later appends | Same as Python |
| Printing a list or dict that contains itself crashed | Same as Python |
| A function table whose functions receive the table itself | Refused: `calling a value of type Any` |
| Subclass override with a wider parameter type than the base | Refused, naming the parameter |

The last two were already broken before this work (wrong output and a build
failure). They now stop at conversion with a message.

## Checks run on the final code

- `depyler-engine` tests: 46 passed, 0 failed.
- The review's failing programs, compared with Python: all match except the two
  refusals above.
- `examples/mini_sql.py`: same output as Python.
- New test programs `p32_shared_unknown` and `p33_alias_review`: expected output
  matches real Python.

## Not run

- The full workspace test suite, and clippy.
- A rebuild of everything in `examples/` against the final code. It was done for
  the first version of the fix only (350 programs, same output as before).
- The socket code on Linux or macOS.
