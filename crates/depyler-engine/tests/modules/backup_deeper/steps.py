def count():
    for i in range(2):
        print("step", i)
        yield i


steps = count()
# nothing uses this, but making it runs the generator
SEEN = list(steps)
TOTAL = 4
