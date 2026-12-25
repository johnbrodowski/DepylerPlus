from typing import Callable

def make_counter(step: int) -> Callable[[], int]:
    total = 0
    def bump() -> int:
        nonlocal total
        total += step
        return total
    return bump

def main() -> None:
    c = make_counter(3)
    c()
    print(c())

main()
