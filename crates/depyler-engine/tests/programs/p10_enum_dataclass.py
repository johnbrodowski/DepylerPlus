from dataclasses import dataclass, field
from enum import Enum

class Level(Enum):
    LOW = "low"
    HIGH = "high"

@dataclass
class Item:
    name: str
    level: Level = Level.LOW
    tags: list[str] = field(default_factory=list)

def main() -> None:
    a = Item("x")
    b = Item("y", Level.HIGH, ["t"])
    a.tags.append("new")
    print(a, b.level.value, a == Item("x"), b.tags)

main()
