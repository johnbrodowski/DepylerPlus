import queue
import threading
import time
from threading import Thread, Lock

total = 0
lock = Lock()
log: list[str] = []


def add(name: str, times: int, step: int = 1) -> None:
    global total
    for i in range(times):
        with lock:
            total += step
    with lock:
        log.append(name)


class Counter:
    def __init__(self) -> None:
        self.hits = 0
        self.guard = threading.RLock()

    def bump(self, times: int) -> None:
        for i in range(times):
            with self.guard:
                with self.guard:
                    self.hits += 1


class Worker(threading.Thread):
    def __init__(self, number: int, results: dict[int, int]) -> None:
        super().__init__()
        self.number = number
        self.results = results

    def run(self) -> None:
        self.results[self.number] = self.number * self.number


class Server:
    def __init__(self) -> None:
        self.ready = threading.Event()
        self.go = threading.Event()
        self.seen: list[str] = []

    def serve(self) -> None:
        self.ready.set()
        self.go.wait()
        self.seen.append("served by " + threading.current_thread().name)


def fail() -> None:
    raise ValueError("bad input")


def main() -> None:
    threads = [threading.Thread(target=add, args=(f"t{i}", 500)) for i in range(4)]
    threads.append(Thread(target=add, args=("kw",), kwargs={"times": 100, "step": 3}))
    for t in threads:
        t.start()
    for t in threads:
        t.join()
    print(total, sorted(log), [t.is_alive() for t in threads])

    counter = Counter()
    pair = [threading.Thread(target=counter.bump, args=(1000,)) for _ in range(3)]
    for t in pair:
        t.start()
    for t in pair:
        t.join()
    print(counter.hits)

    results: dict[int, int] = {}
    workers = [Worker(n, results) for n in range(5)]
    for w in workers:
        w.start()
    for w in workers:
        w.join()
    print(sorted(results.items()))

    server = Server()
    named = threading.Thread(target=server.serve, name="server-1", daemon=True)
    print(named.name, named.daemon, named.is_alive())
    named.start()
    server.ready.wait()
    print("alive", named.is_alive(), server.go.is_set(), server.go.wait(0.01))
    server.go.set()
    # busy waiting, with nothing in the loop that blocks
    while named.is_alive():
        pass
    print(server.seen)
    try:
        named.start()
    except RuntimeError as e:
        print(e)

    flags: list[bool] = []
    spinner = threading.Thread(target=lambda_free, args=(flags,))
    spinner.start()
    while not flags:
        pass
    spinner.join()
    print("flags", flags)

    jobs: queue.Queue = queue.Queue()
    done: list[int] = []

    def consume() -> None:
        while True:
            item = jobs.get()
            if item is None:
                jobs.task_done()
                break
            done.append(item)
            jobs.task_done()

    consumer = threading.Thread(target=consume)
    consumer.start()
    for n in range(10):
        jobs.put(n)
    jobs.put(None)
    jobs.join()
    consumer.join()
    print(done, jobs.empty(), jobs.qsize())
    try:
        jobs.get_nowait()
    except queue.Empty:
        print("empty")

    gate = threading.Semaphore(2)
    print(gate.acquire(), gate.acquire(), gate.acquire(blocking=False))
    gate.release()
    print(gate.acquire(timeout=0.01))
    held = threading.Lock()
    held.acquire()
    print(held.locked(), held.acquire(False), held.acquire(timeout=0.01))
    held.release()
    try:
        held.release()
    except RuntimeError as e:
        print(e)

    broken = threading.Thread(target=fail)
    broken.start()
    broken.join()
    time.sleep(0)
    print("main goes on", broken.is_alive(), threading.active_count())
    last = threading.Thread(target=add, args=("last", 1))
    last.start()


def lambda_free(flags: list[bool]) -> None:
    time.sleep(0.01)
    flags.append(True)


main()
print("end of main")
