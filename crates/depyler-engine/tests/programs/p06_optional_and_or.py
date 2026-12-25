def label(name: str | None) -> str:
    return name or "none"

def longest(words: list[str]) -> str | None:
    best: str | None = None
    for w in words:
        if best is None or len(w) > len(best):
            best = w
    return best

def main() -> None:
    print(label(longest([])), label(longest(["a", "bbb", "cc"])))

main()
