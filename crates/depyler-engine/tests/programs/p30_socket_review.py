# Found by review of the socket and select support. Every socket that can wait
# has a time limit, so a fault shows as an error rather than a hang
import select
import socket
from socket import timeout

server = socket.create_server(("127.0.0.1", 0), backlog=200)
server.settimeout(5)


def connect():
    return socket.create_connection(server.getsockname(), timeout=2)


def closed_when_dropped():
    client = connect()
    conn, _ = server.accept()
    conn = None
    print(client.recv(1))
    client.close()


def closed_when_replaced():
    first = connect()
    conn, _ = server.accept()
    second = connect()
    conn, _ = server.accept()
    print(first.recv(1))
    conn.send(b"2")
    print(second.recv(1))
    one = two = connect()
    held, _ = server.accept()
    one = None
    two = None
    print(held.recv(1))


def loop_with_untyped_list():
    listener = socket.create_server(("127.0.0.1", 0))
    client = socket.create_connection(listener.getsockname(), 5)
    inputs = [listener]
    outputs = []
    for turn in range(2):
        r, w, _ = select.select(inputs, outputs, [], 1)
        for s in r:
            if s is listener:
                conn, _ = s.accept()
                inputs.append(conn)
                outputs.append(conn)
        for s in w:
            s.send(b"ok")
            outputs.remove(s)
    print(client.recv(2))


def known_only_at_run_time():
    box = {"s": socket.socket(), "c": socket.socket(), "n": 1}
    listener = box["s"]
    listener.setsockopt(socket.SOL_SOCKET, socket.SO_KEEPALIVE, 1)
    print(listener.getsockopt(socket.SOL_SOCKET, socket.SO_KEEPALIVE) != 0)
    listener.bind(("127.0.0.1", 0))
    listener.listen()
    listener.listen(5)
    listener.settimeout(2)
    print(listener.gettimeout(), listener.getblocking())
    client = box["c"]
    client.settimeout(2)
    client.connect(listener.getsockname())
    conn, address = listener.accept()
    print(address[0], conn.getpeername() == client.getsockname())
    other = {"s": socket.socket(), "n": 1}
    other["s"].settimeout(2)
    print(other["s"].connect_ex(listener.getsockname()))


def names_of_types():
    s = socket.socket()
    print(type(s) is socket.socket, type(s))
    listener = socket.create_server(("127.0.0.1", 0))
    listener.settimeout(0.01)
    try:
        listener.accept()
    except OSError as e:
        print(type(e) is socket.timeout, type(e) is socket.error, type(e) is TimeoutError)
        print(type(e) is timeout, type(e) != socket.timeout, type(e))
        print(e.errno, e.strerror, e.filename)
    try:
        socket.create_connection(("no-such-host.invalid", 1), timeout=5)
    except OSError as e:
        print(type(e) is socket.gaierror, type(e), type(e).__name__)


def refused_twice():
    listener = socket.create_server(("127.0.0.1", 0))
    at = listener.getsockname()
    listener.close()
    s = socket.socket()
    try:
        s.connect(at)
    except OSError as e:
        print(type(e).__name__, e.filename)
        print(s.connect_ex(at) == e.errno)


def after_shutdown_and_close():
    client = connect()
    conn, _ = server.accept()
    client.settimeout(0.2)
    client.shutdown(socket.SHUT_RD)
    try:
        print("end" if client.recv(1) == b"" else "data")
    except TimeoutError:
        print("end")
    client.close()
    try:
        client.recv(1)
    except OSError as e:
        print(type(e).__name__)
    try:
        client.send(b"a")
    except OSError as e:
        print(type(e).__name__)


def many():
    near = []
    far = []
    for i in range(200):
        near.append(connect())
        conn, _ = server.accept()
        far.append(conn)
    both = near + far
    r, w, x = select.select(both, both, both, 0)
    print(len(r), len(w), len(x))
    for s in both:
        s.close()


def released_in_other_ways():
    box = {"s": server, "n": 1}
    client = connect()
    conn, _ = box["s"].accept()
    conn = None
    print(client.recv(1))
    other = connect()
    first, *rest = server.accept()
    first = None
    print(other.recv(1))
    third = connect()
    pair = server.accept()
    conn, _ = pair
    pair = None
    conn = None
    print(third.recv(1))
    f, n = open("note.txt", "w"), 1
    f.write("kept")
    f = None
    print(open("note.txt").read(), n)


at_module_level = connect()
accepted, _ = server.accept()
accepted = None
print(at_module_level.recv(1))
closed_when_dropped()
closed_when_replaced()
loop_with_untyped_list()
known_only_at_run_time()
names_of_types()
refused_twice()
after_shutdown_and_close()
many()
released_in_other_ways()
server.close()
