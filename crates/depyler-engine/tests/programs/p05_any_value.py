from typing import Any

def show(v: Any) -> str:
    if v is None:
        return "null"
    if isinstance(v, bool):
        return "yes" if v else "no"
    if isinstance(v, list):
        return "[" + ", ".join(show(x) for x in v) + "]"
    return str(v)

def main() -> None:
    print(show([1, 2.5, "a", None, True, [3]]))

main()
