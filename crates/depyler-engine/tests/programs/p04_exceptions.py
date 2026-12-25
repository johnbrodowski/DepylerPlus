class BadInput(Exception):
    def __init__(self, message: str, line: int) -> None:
        super().__init__(message)
        self.line = line

def parse(text: str, line: int) -> int:
    try:
        return int(text)
    except ValueError as exc:
        raise BadInput(f"bad number {text}", line) from exc

def main() -> None:
    for i, text in enumerate(["4", "x", "7"], start=1):
        try:
            print(parse(text, i) * 2)
        except BadInput as exc:
            print(f"line {exc.line}: {exc}")

main()
