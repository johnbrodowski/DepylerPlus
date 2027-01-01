# DEPYLER-ENGINE-HASHLIB: `hashlib`, and what was found on the way

**Done:** 2027-01-01. **Severity of what was found:** P0 (wrong answers without a word)

`hashlib.sha256` was the first stop of 13 of the 116 odysseus scripts.

## Added

- **`hashlib`** (`runtime/hashes.rs`): `md5`, `sha1`, `sha224`, `sha256`, `sha384`, `sha512`,
  `new` with the spellings Python takes, `file_digest`, and the methods of a hash. Other
  kinds, such as `sha3_256` and `blake2b`, are refused.
- **`Path.parents`**: indexes, slices, loops, `in` and `len`, also on a path whose type is only
  known while running, as one from `argparse` is.
- **`int(text, 16) % n`** for a number of any size, as in choosing a bucket from a digest.

## Found and fixed

Three reviewers compared about 140 small programs with Python 3.12. The code around the new
parts had these faults:

| What | Was |
|------|-----|
| `json.dumps(x, default=str)` | the option was ignored, so a path or a set raised `TypeError` |
| `json.dumps(x, **options)` | the options were ignored; now refused, as is `**` for every library function without support for it |
| `try: import json` / `except ImportError: json = None` | the name counted as `None` although the import had worked |
| `json.dumps("\x7f")` | the character was not escaped |
| `json.loads` of `01`, `1.`, `+1` | accepted; Python refuses them |
| `json.loads` of a number over 64 bits | called invalid JSON; now `OverflowError` |
| paths on Windows | compared, sorted and hashed with a difference between `A` and `a` |
| `Path.with_suffix("json")`, `with_name("")` | accepted; Python raises `ValueError` |
| `Path("x.").suffix`, `Path("//server/share")` | `.` instead of nothing; `/` instead of `\` |
| `hash(x)` of a number, or of an object with `__hash__` | another number than Python's |
| `row.get("k") in names`, where the value is of another type | raised `TypeError` instead of `False` |
| a generator written `-> Iterable[int]` | the Rust did not compile |

Tests: `p71_hashlib`, `p72_path_parents`, `p73_json_default`, `p74_review_hashlib`.

## Still refused or different

- A hash function used as a value: `{"md5": hashlib.md5}`, `f = hashlib.md5`,
  `getattr(hashlib, name)`, `hashlib.algorithms_available`. `hashlib.new(name)` works.
- `hmac`, `int.from_bytes`, `io.BytesIO`, `dataclasses.asdict`.
- `Path.glob`, `rglob`, `relative_to`, `as_posix`, `replace`, `parts`, `cwd`; `os.walk`.
- `del row["k"]` on a value of unknown type, `d.update(k=v)`, setting `sys.argv`.
- A whole digest kept as a number, `n = int(digest, 16)`, does not fit in 64 bits and stops with
  `OverflowError`.
- `hash()` of a tuple or a fraction gives another number than Python's. In Python, that of a text
  changes from run to run.
