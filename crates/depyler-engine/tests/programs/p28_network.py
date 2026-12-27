import select
import socket


class Hub:
    def __init__(self, family):
        self.family = family
        self.listener = None
        self.names = {}
        self.clients = []

    def start(self):
        self.listener = socket.socket(self.family, socket.SOCK_STREAM)
        self.listener.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        self.listener.bind(("127.0.0.1", 0))
        self.listener.listen(5)
        return self.listener.getsockname()[1]

    def pump(self):
        ready, _, _ = select.select([self.listener] + self.clients, [], [], 1.0)
        for sock in ready:
            if sock is self.listener:
                conn, address = self.listener.accept()
                self.clients.append(conn)
                print("accepted from", address[0])
            else:
                self.read(sock)

    def read(self, sock):
        data = sock.recv(4096)
        if not data:
            print(self.names.get(sock, "?"), "left")
            self.clients.remove(sock)
            del self.names[sock]
            sock.close()
            return
        for line in data.split(b"\r\n"):
            if not line:
                continue
            word, _, rest = line.partition(b" ")
            if word == b"NAME":
                self.names[sock] = rest.decode()
                sock.sendall(b"HELLO " + rest + b"\r\n")
            elif word == b"SAY":
                self.broadcast(sock, rest)

    def broadcast(self, sender, text):
        for other in self.clients:
            if other is not sender:
                other.sendall(self.names[sender].encode() + b": " + text + b"\r\n")

    def stop(self):
        for sock in self.clients:
            sock.close()
        self.listener.close()


def dial(port):
    sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    sock.connect(("127.0.0.1", port))
    return sock


def settle(hub, rounds):
    for _ in range(rounds):
        hub.pump()


def chat() -> None:
    hub = Hub(socket.AF_INET)
    port = hub.start()
    print(port > 0, hub.listener.fileno() > 0)
    alice = dial(port)
    settle(hub, 1)
    bob = dial(port)
    settle(hub, 1)
    sent = alice.send(b"NAME alice\r\n")
    print("sent", sent)
    settle(hub, 1)
    bob.sendall(b"NAME bob\r\n")
    settle(hub, 1)
    print(alice.recv(100))
    print(bob.recv(100))
    alice.sendall(b"SAY hello bob\r\n")
    settle(hub, 1)
    print(bob.recv(100).decode().rstrip())
    bob.sendall("SAY héllo alice\r\n".encode("utf-8"))
    settle(hub, 1)
    print(alice.recv(100).decode("utf-8").rstrip())
    idle, _, _ = select.select([alice, bob], [], [], 0)
    print("waiting:", idle)
    _, writable, _ = select.select([], [alice, bob], [], 1.0)
    print("writable:", len(writable))
    bob.shutdown(socket.SHUT_WR)
    settle(hub, 1)
    print(bob.recv(100))
    bob.close()
    alice.close()
    settle(hub, 1)
    print(len(hub.clients), len(hub.names))
    hub.stop()


def failures() -> None:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as server:
        server.bind(("127.0.0.1", 0))
        server.listen()
        port = server.getsockname()[1]
        with dial(port) as client:
            conn, _ = server.accept()
            client.settimeout(0.05)
            try:
                client.recv(10)
            except socket.timeout as error:
                print("timed out:", error)
            client.setblocking(False)
            try:
                client.recv(10)
            except BlockingIOError:
                print("nothing to read yet")
            client.setblocking(True)
            conn.sendall(b"0123456789")
            conn.close()
            pieces = []
            while True:
                piece = client.recv(4)
                if piece == b"":
                    break
                pieces.append(piece)
            print(b"".join(pieces))
    try:
        dial(port)
    except ConnectionRefusedError:
        print("refused")
    try:
        dial(port)
    except socket.error:
        print("still refused")
    closed = socket.socket()
    closed.close()
    try:
        closed.send(b"x")
    except OSError:
        print("closed socket")


chat()
failures()
print(socket.gethostbyname("localhost"), len(socket.gethostname()) > 0)
