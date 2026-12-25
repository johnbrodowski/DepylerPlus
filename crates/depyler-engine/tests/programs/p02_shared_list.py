def add(items: list[int], value: int) -> None:
    items.append(value)

def main() -> None:
    a = [1, 2]
    b = a
    b.append(3)
    add(a, 4)
    print(a, b)

main()
