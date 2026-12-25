def main() -> None:
    groups: dict[str, list[int]] = {}
    for name, n in [("b", 3), ("a", 1), ("b", 2)]:
        groups.setdefault(name, []).append(n)
    for name, items in groups.items():
        print(f"{name:<4}|{sum(items):>5}|{len(items) / 3:.2%}")
    print(sorted(groups, key=lambda k: (-len(groups[k]), k)))

main()
