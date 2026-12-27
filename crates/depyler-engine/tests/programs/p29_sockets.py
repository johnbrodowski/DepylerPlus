import select
import socket
from socket import AF_INET, SOCK_STREAM


class Peer:
    def __init__(self, port: int) -> None:
        self.sock: socket.socket | None = None
        self.port = port
        self.buffer = b""

    def open(self) -> socket.socket:
        self.sock = socket.create_connection(("127.0.0.1", self.port), timeout=5)
        return self.sock

    def lines(self) -> list[bytes]:
        found = []
        while b"\n" not in self.buffer:
            data = self.sock.recv(3)
            if not data:
                return found
            self.buffer += data
        while b"\n" in self.buffer:
            line, _, self.buffer = self.buffer.partition(b"\n")
            found.append(line)
        return found


def server() -> None:
    listener = socket.create_server(("127.0.0.1", 0), backlog=4)
    port = listener.getsockname()[1]
    peer = Peer(port)
    near = peer.open()
    far, where = listener.accept()
    print(where[0], where[1] == near.getsockname()[1], far.getpeername() == near.getsockname())
    print(near.getpeername()[1] == port, near.gettimeout(), far.gettimeout(), listener.getblocking())
    print(far.family, far.type, far.proto == 0 or far.proto == 6, far.family == AF_INET, far.type == SOCK_STREAM)
    far.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
    print(far.getsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY) != 0)
    far.sendall(b"one\ntwo\nthr")
    far.sendall(bytes("ee\n", "utf-8"))
    print(peer.lines())
    print(peer.lines())
    # the rest is read now, so that only `far` has something to read later
    print(near.recv(10))
    members = {far, near}
    names = {far: "far", near: "near"}
    print(far in members, far == near, far != near, len(members), names[far], names.get(near))
    ready, _, broken = select.select(members, [], [], 0.01)
    print(len(ready), len(broken))
    near.send(b"x")
    ready, _, _ = select.select(members, (), (), 5)
    print(ready == [far], ready[0] is far, names[ready[0]], far.recv(10))
    far.settimeout(1)
    print(far.gettimeout(), far.getblocking())
    far.settimeout(None)
    print(far.gettimeout())
    far.settimeout(0.01)
    try:
        far.recv(1)
    except OSError as error:
        print(isinstance(error, socket.timeout), isinstance(error, TimeoutError), error, error.args)
    far.setblocking(False)
    print(far.gettimeout(), far.getblocking())
    try:
        far.recv(1)
    except (BlockingIOError, InterruptedError) as error:
        print("blocked", error.errno is not None, isinstance(error, socket.error))
    try:
        listener.settimeout(0.01)
        listener.accept()
    except socket.timeout:
        print("nobody came")
    with far:
        print(far.fileno() > 0)
    print(far.fileno())
    near.close()
    near.close()
    print(near.fileno(), str(near).split(", proto")[0])
    try:
        select.select([near], [], [], 0)
    except ValueError as error:
        print(error)
    try:
        near.recv(1)
    except OSError as error:
        print("closed", error.errno is not None)
    listener.close()
    probe = socket.socket(AF_INET, SOCK_STREAM)
    probe.settimeout(5)
    print(probe.connect_ex(("127.0.0.1", port)) != 0)
    probe.close()


def errors() -> None:
    try:
        socket.create_connection(("127.0.0.1", 1), timeout=5)
    except ConnectionError as error:
        print("no one there", isinstance(error, ConnectionRefusedError), isinstance(error, socket.timeout))
    try:
        socket.create_connection(("no-such-host.invalid", 1), timeout=5)
    except socket.gaierror as error:
        print("unknown host", isinstance(error, OSError))
    try:
        raise socket.timeout("too slow")
    except TimeoutError as error:
        print(error, repr(error))
    try:
        raise ConnectionResetError("gone")
    except socket.error as error:
        print(error, repr(error))
    sock = socket.socket()
    try:
        sock.settimeout(-1.0)
    except ValueError as error:
        print(error)
    try:
        sock.connect(("127.0.0.1", 70000))
    except OverflowError as error:
        print(error)
    try:
        sock.recv(-1)
    except ValueError as error:
        print(error)
    try:
        select.select([], [], [], -1)
    except ValueError as error:
        print(error)
    for seconds in (float("inf"), float("nan")):
        try:
            sock.settimeout(seconds)
        except (OverflowError, ValueError) as error:
            print(error)
    listener = socket.create_server(("127.0.0.1", 0))
    out = socket.create_connection(("localhost", listener.getsockname()[1]), 10)
    print(out.gettimeout(), out.getpeername()[0])
    back, _ = listener.accept()
    # a socket that has hung up can still be written to, as `select` sees it
    back.shutdown(socket.SHUT_RDWR)
    _, writable, _ = select.select([], [back], [], 2)
    print(len(writable))
    for each in (back, out, listener, sock):
        each.close()


server()
errors()
