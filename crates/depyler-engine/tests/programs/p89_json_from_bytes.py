"""`json.loads` of bytes, in any of the ways JSON is written, and of values of unknown type."""
import json
import tempfile
from pathlib import Path


def tried(data):
    try:
        print(repr(json.loads(data)))
    except ValueError as e:
        print(type(e).__name__, e)
    except TypeError as e:
        print("TypeError", e)


def typed(data: bytes) -> None:
    print(json.loads(data))


text = '{"a": [1, 2.5, null], "é": "日本 😀"}'
typed(text.encode("utf-8"))
typed(b"[true]")
print(json.loads(bytearray(b'{"b": 2}')), json.loads("[3]"))
for item in (text, text.encode("utf-8"), b"\xef\xbb\xbf[1]", b"\xff\xfe[\x001\x00]\x00", b"\xfe\xff\x00[\x001\x00]",
             b"[\x001\x00]\x00", b"\x00[\x001\x00]", b"\xff\xfe\x00\x00[\x00\x00\x00]\x00\x00\x00", b"[\x00\x00\x00]\x00\x00\x00",
             b"\x00\x00\x00[\x00\x00\x00]", b"1\x00", b"\x001", b"12", b"", b"\x00", b"nope", b'["\xff"]', b'{"a": }',
             "\ufeff[1]", "", None, 5, ["a"], {"a": 1}):
    tried(item)
with tempfile.TemporaryDirectory() as folder:
    path = Path(folder) / "x.json"
    path.write_bytes(text.encode("utf-8"))
    raw = path.read_bytes()
    payload = json.loads(raw)
    print(payload.get("é"), payload["a"][1], json.loads(path.read_bytes())["a"])
    path.write_bytes(b"\xff\xfe[\x007\x00]\x00")
    with path.open("rb") as f:
        print(json.load(f))
