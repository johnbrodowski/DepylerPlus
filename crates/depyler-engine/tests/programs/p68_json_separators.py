# json with separators of the program's own
import json
import sys
from typing import Any, Optional

row: dict[str, Any] = {"b": [1, {}, {"x": None}], "a": "café", "c": []}
TIGHT = (",", ":")


def line(value: Any, separators: Optional[tuple[str, str]] = None) -> str:
    return json.dumps(value, separators=separators)


print(json.dumps(row, separators=(",", ":")))
print(json.dumps(row, separators=TIGHT, ensure_ascii=False, sort_keys=True))
print(json.dumps(row, indent=1, separators=(",", ":")))
print(json.dumps(row, separators=("; ", " = ")))
print(json.dumps(row, separators=None))
print(line(row), line(row, TIGHT), line([]))
json.dump(row, sys.stdout, separators=(",", ":"))
print()
print(json.loads(line(row, TIGHT)) == row)
