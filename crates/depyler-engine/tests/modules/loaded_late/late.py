import tally

COUNT = tally.note("late")
NOTE = f"note {COUNT}"
CHOICES = frozenset({"p", "q"} | {NOTE})
