class Task:
    def __init__(self, title: str) -> None:
        self.title = title
        self.done = False

def finish(tasks: list[Task], title: str) -> None:
    for task in tasks:
        if task.title == title:
            task.done = True

def main() -> None:
    tasks = [Task("wash"), Task("cook")]
    first = tasks[0]
    first.done = True
    finish(tasks, "cook")
    print([t.done for t in tasks])

main()
