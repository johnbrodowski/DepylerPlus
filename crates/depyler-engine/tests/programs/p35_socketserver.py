import socket
import socketserver
import threading

lock = threading.Lock()
visits: list[str] = []


class Echo(socketserver.StreamRequestHandler):
    def setup(self) -> None:
        super().setup()
        self.lines = 0

    def handle(self) -> None:
        while True:
            line = self.rfile.readline()
            if not line or line == b"bye\n":
                break
            self.lines += 1
            self.wfile.write(b"echo " + line)
        with lock:
            visits.append(f"{self.client_address[0]} sent {self.lines}")

    def finish(self) -> None:
        self.wfile.write(b"done\n")
        super().finish()


class Shout(socketserver.BaseRequestHandler):
    def handle(self) -> None:
        data = self.request.recv(1024)
        if data == b"stop":
            self.request.sendall(b"stopping")
            self.server.shutdown()
            return
        if data == b"fail":
            raise ValueError("asked to fail")
        self.request.sendall(data.upper())


class Threaded(socketserver.ThreadingMixIn, socketserver.TCPServer):
    daemon_threads = True
    allow_reuse_address = True


def read_line(conn: socket.socket) -> bytes:
    got = b""
    while not got.endswith(b"\n"):
        more = conn.recv(1)
        if not more:
            break
        got += more
    return got


def talk(address: tuple[str, int], data: bytes) -> bytes:
    with socket.create_connection(address) as conn:
        conn.sendall(data)
        got = b""
        while True:
            more = conn.recv(1024)
            if not more:
                return got
            got += more


def client(address: tuple[str, int], name: str, replies: dict[str, bytes]) -> None:
    replies[name] = talk(address, name.encode() + b"\nbye\n")


def several_at_once() -> None:
    server = socketserver.ThreadingTCPServer(("127.0.0.1", 0), Echo)
    server.daemon_threads = True
    address = server.server_address
    running = threading.Thread(target=server.serve_forever, daemon=True)
    running.start()

    # the first user stays connected while the others come and go
    first = socket.create_connection(address)
    first.sendall(b"one\n")
    print(read_line(first))
    replies: dict[str, bytes] = {}
    others = [threading.Thread(target=client, args=(address, f"user{i}", replies)) for i in range(5)]
    for t in others:
        t.start()
    for t in others:
        t.join()
    for name in sorted(replies):
        print(name, replies[name])
    first.sendall(b"two\nbye\n")
    print(read_line(first))
    print(read_line(first))
    first.close()

    server.shutdown()
    running.join()
    server.server_close()
    print(sorted(visits), running.is_alive())


def subclass_and_stop() -> None:
    with Threaded(("127.0.0.1", 0), Shout) as server:
        running = threading.Thread(target=server.serve_forever)
        running.start()
        address = server.server_address
        print(talk(address, b"hello"))
        print(talk(address, b"fail"))
        print(talk(address, b"stop"))
        running.join()
    print("closed", server.daemon_threads)


def one_at_a_time() -> None:
    server = socketserver.TCPServer(("127.0.0.1", 0), Shout)
    running = threading.Thread(target=server.serve_forever, kwargs={"poll_interval": 0.05})
    running.start()
    print(talk(server.server_address, b"single"))
    server.shutdown()
    server.server_close()


several_at_once()
subclass_and_stop()
one_at_a_time()
