"""Requests to a server of its own: what is sent, and every kind of answer."""
import contextlib
import http.client
import json
import socket
import threading
import urllib.error
import urllib.parse
import urllib.request
from typing import Any
from urllib.request import Request

PLAIN = "HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=UTF-8\r\nX-A: 1\r\nx-a: 2\r\nContent-Length: 12\r\n\r\nhello\nworld\n"
CHUNKED = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n"
ANSWERS = {
    "/plain": PLAIN,
    "/json": 'HTTP/1.1 200 OK\r\nContent-Length: 15\r\n\r\n{"a": [1, null]}'.replace("15", "16"),
    "/to-the-end": "HTTP/1.0 200 Fine then\r\n\r\nall of it",
    "/chunks": CHUNKED + "6\r\none\ntw\r\n3;x=y\r\no\nt\r\n0\r\nLater: 1\r\n\r\n",
    "/chunks-cut": CHUNKED + "3\r\nabc\r\na\r\nde",
    "/short": "HTTP/1.1 200 OK\r\nContent-Length: 50\r\n\r\nnot all",
    "/nothing": "",
    "/garbage": "who goes there\r\n\r\n",
    "/404": "HTTP/1.1 404 Not Found\r\nContent-Type: text/html\r\nContent-Length: 7\r\n\r\nno such",
    "/503": "HTTP/1.1 503 Busy\r\nRetry-After: 9\r\n\r\n",
    "/204": "HTTP/1.1 204 No Content\r\n\r\n",
    "/moved": "HTTP/1.1 302 Found\r\nLocation: /echo?a=b c#part\r\nContent-Length: 0\r\n\r\n",
    "/moved-for-good": "HTTP/1.1 308 Permanent Redirect\r\nLocation: echo\r\nContent-Length: 0\r\n\r\n",
    "/round": "HTTP/1.1 301 Moved\r\nLocation: /round\r\nContent-Length: 0\r\n\r\n",
    "/to-a-file": "HTTP/1.1 302 Found\r\nLocation: file:///etc/passwd\r\nContent-Length: 0\r\n\r\n",
}


def received(connection: socket.socket) -> str:
    """The whole request, body included."""
    data = b""
    while b"\r\n\r\n" not in data:
        part = connection.recv(4096)
        if not part:
            return ""
        data += part
    head, _, body = data.partition(b"\r\n\r\n")
    wanted = 0
    for line in head.decode("latin-1").split("\r\n"):
        if line.lower().startswith("content-length:"):
            wanted = int(line.split(":")[1])
    while len(body) < wanted:
        body += connection.recv(4096)
    return head.decode("latin-1") + "\r\n\r\n" + body.decode("latin-1")


def serve(listener: socket.socket) -> None:
    while True:
        connection, _ = listener.accept()
        request = received(connection)
        if request.startswith("STOP"):
            connection.close()
            return
        if request:
            path = request.split(" ")[1].split("?")[0]
            if path.startswith("http://"):
                path = "/echo"
            answer = ANSWERS.get(path)
            if answer is None:
                answer = f"HTTP/1.1 200 OK\r\nContent-Length: {len(request)}\r\n\r\n{request}"
            connection.sendall(answer.encode("latin-1"))
        connection.close()


class Client:
    def __init__(self, base: str, port: int) -> None:
        self.base = base
        self.port = str(port)

    def hide(self, text: object) -> str:
        return str(text).replace(self.port, "PORT")

    def ask(self, request: Any, data: bytes | None = None) -> None:
        """Show what comes of a request."""
        try:
            with urllib.request.urlopen(request, data, timeout=10) as answer:
                print("  ", answer.status, answer.reason, self.hide(answer.url), answer.headers.get_content_type(), self.hide(answer.read()))
        except urllib.error.HTTPError as error:
            print("  ", type(error).__name__, error, error.code, self.hide(error.url), error.headers.get("Retry-After"), error.read())
        except urllib.error.URLError as error:
            print("  ", type(error).__name__, self.hide(error), type(error.reason).__name__)
        except http.client.IncompleteRead as error:
            print("  ", type(error).__name__, error, error.partial, error.expected)
        except (OSError, ValueError, TypeError, http.client.HTTPException) as error:
            print("  ", type(error).__name__, error, isinstance(error, ConnectionError))

    def call(self, method: str, path: str, body: dict[str, Any] | None = None) -> Any:
        data = None if body is None else json.dumps(body).encode("utf-8")
        request = urllib.request.Request(f"{self.base}{path}", data=data, headers={"Content-Type": "application/json", "X-Token": "t"}, method=method)
        with urllib.request.urlopen(request, timeout=10) as answer:
            text = answer.read().decode("utf-8")
            return json.loads(text) if text.startswith("{") else self.hide(text)


def reading(base: str) -> None:
    with urllib.request.urlopen(base + "/plain") as answer:
        headers = answer.headers
        print(answer.code, answer.getcode(), answer.msg, answer.version, answer.length, answer.closed)
        print(len(headers), headers.items(), dict(headers), headers["X-a"], headers["nope"], "x-A" in headers, headers.get_all("X-A"))
        print(headers.get_content_charset(), answer.getheader("X-A"), answer.getheader("q", "none"), headers.get("q", "none"), list(headers.keys()))
        print(answer.read(2), answer.readline(), answer.read(0), answer.length, [line for line in answer], answer.read(), answer.isclosed())
    print(answer.closed, answer.status)
    with contextlib.closing(urllib.request.urlopen(base + "/chunks")) as answer:
        for line in answer:
            print(line)
    with urllib.request.urlopen(base + "/chunks") as answer:
        print(answer.read(4), answer.read(4), answer.readlines())
    with urllib.request.urlopen(base + "/json") as first, urllib.request.urlopen(base + "/json") as second:
        print(json.load(first), json.load(second)["a"])


def sending(client: Client) -> None:
    request = Request(client.base + "/echo#part", headers={"user-agent": "me", "ACCEPT": "x/y"})
    request.add_header("x-one", "1")
    request.add_unredirected_header("X-two", "2")
    print(client.hide(request.full_url), request.selector, request.get_method(), request.data, request.headers, request.get_header("X-two"), request.has_header("X-three"))
    client.ask(request)
    request.data = b"more"
    request.headers["X-Three"] = 3
    print(request.get_method())
    client.ask(request)
    request.method = "PUT"
    client.ask(request, b"instead")
    client.ask(Request(client.base + "/echo", method="DELETE"))
    client.ask(Request(client.base + "/echo", method="POST"))
    client.ask(client.base + "/echo", urllib.parse.urlencode({"a": "b c"}).encode("ascii"))
    client.ask(Request(client.base + "/moved", b"gone", {"Content-Type": "a/b", "X-Kept": "1"}))
    client.ask(Request(client.base + "/moved-for-good", b"kept"))
    client.ask(Request(client.base + "/echo", data="text"))
    client.ask(Request(client.base + "/echo", headers={"X": "a\nInjected: 1"}))
    client.ask(Request(client.base + "/echo", headers={"X: 1\r\nInjected": "1"}))


def main() -> None:
    listener = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    listener.bind(("127.0.0.1", 0))
    listener.listen(20)
    port = listener.getsockname()[1]
    server = threading.Thread(target=serve, args=(listener,))
    server.start()
    base = f"http://127.0.0.1:{port}"
    client = Client(base, port)
    for path in ANSWERS:
        print(path)
        client.ask(base + path)
    reading(base)
    sending(client)
    print(client.call("GET", "/json"))
    print(client.call("POST", "/echo", {"b": [1, 2.5]}))
    for bad in ("nothing", "", "foo://x", "http:///x", "http://[::1/", "http://127.0.0.1:ab/", "http://a b/", "http://a..b/", base + "/a b"):
        print(repr(client.hide(bad)))
        client.ask(bad)
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({"http": base}))
    opener.addheaders = [("User-Agent", "mine")]
    with opener.open("http://somewhere.invalid/x?y=1", timeout=10) as answer:
        print(answer.status, answer.read())
    with socket.create_connection(("127.0.0.1", port)) as last:
        last.sendall(b"STOP / HTTP/1.1\r\n\r\n")
    server.join()
    listener.close()
    try:
        urllib.request.urlopen(base + "/plain", timeout=10)
    except urllib.error.URLError as error:
        print(type(error).__name__, isinstance(error, OSError), isinstance(error.reason, (ConnectionRefusedError, TimeoutError)))
    made = urllib.error.URLError("made here")
    print(made, repr(made), made.reason, made.args, issubclass(urllib.error.HTTPError, OSError))


main()
