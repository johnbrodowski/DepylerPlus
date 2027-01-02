# The `httpx` stand-in, asked by a program that is its own server
import socket
import threading
import time

import httpx

OK = "HTTP/1.1 200 OK\r\n"
ANSWERS = {
    "/set": OK + 'Set-Cookie: a=1; Path=/\r\nSet-Cookie: b="q r"; Path=/deep; HttpOnly\r\nSet-Cookie: c=3; Max-Age=0\r\n'
    "Set-Cookie: d=4; Expires=Wed, 21 Oct 2015 07:28:00 GMT\r\nSet-Cookie: e=5; Domain=other.com\r\nSet-Cookie: s=6; Secure\r\nContent-Length: 2\r\n\r\nok",
    "/go": "HTTP/1.1 302 Found\r\nLocation: /echo?from=go\r\nContent-Length: 5\r\n\r\nmoved",
    "/go307": "HTTP/1.1 307 Temporary Redirect\r\nLocation: /echo\r\nContent-Length: 0\r\n\r\n",
    "/loop": "HTTP/1.1 302 Found\r\nLocation: /loop\r\nContent-Length: 0\r\n\r\n",
    "/missing": "HTTP/1.1 404 Not Found\r\nContent-Length: 2\r\n\r\nno",
    "/broken": 'HTTP/1.1 503 Service Unavailable\r\nContent-Type: application/json\r\nContent-Length: 7\r\n\r\n{"x":1}',
    "/lines": OK + 'Content-Type: text/event-stream\r\n\r\ndata: {"a": 1}\n\ndata: é\r\n\ntwo\rone\nend',
    "/latin": OK + "Content-Type: text/plain; charset=ISO-8859-1\r\nContent-Length: 1\r\n\r\né",
    "/slow": OK + "Content-Length: 4\r\n\r\nlate",
    "/hang": "",
    "/cut": OK + "Content-Length: 50\r\n\r\nshort",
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
            answer = ANSWERS.get(path)
            if answer is None:
                answer = f"HTTP/1.1 200 OK\r\nContent-Length: {len(request)}\r\n\r\n{request}"
            if path == "/slow":
                time.sleep(1)
            try:
                connection.sendall(answer.encode("utf-8") if path == "/lines" else answer.encode("latin-1"))
            except OSError:
                pass
        connection.close()


listener = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
listener.bind(("127.0.0.1", 0))
listener.listen(5)
port = listener.getsockname()[1]
base = f"http://127.0.0.1:{port}"
server = threading.Thread(target=serve, args=(listener,))
server.start()


def show(r: httpx.Response) -> None:
    text = r.text.replace(str(port), "PORT").replace("\r\n", "|")
    print(r.status_code, r.reason_phrase, r.url.replace(base, ""), [h.status_code for h in r.history], text)


with httpx.Client(headers={"X-One": "1"}) as c:
    show(c.post(base + "/echo", json={"b": [1, 2.5, None, True], "é": "ü"}))
    show(c.post(base + "/echo", data={"n": 1, "t": True, "f": False, "z": None, "l": ["a", "b c"]}))
    show(c.post(base + "/echo"))
    show(c.put(base + "/echo", content="text é", headers={"Content-Type": "text/plain"}))
    show(c.get(base + "/echo", params={"q": "a b&c", "n": 3}, headers={"X-One": "2"}))
    show(c.delete(base + "/echo?x=1", timeout=15))
    show(c.get(base + "/set"))
    print(c.cookies.items())
    show(c.get(base + "/echo"))
    show(c.get(base + "/deep/er"))
    show(c.get(base + "/go"))
    show(c.get(base + "/go", follow_redirects=True))
    show(c.post(base + "/go307", data={"a": 1}, follow_redirects=True))
    show(c.post(base + "/go", data={"a": 1}, follow_redirects=True))
    try:
        c.get(base + "/loop", follow_redirects=True)
    except httpx.TooManyRedirects as e:
        print(type(e).__name__, e)
    for path in ("/missing", "/broken", "/go"):
        try:
            c.get(base + path).raise_for_status()
        except httpx.HTTPStatusError as e:
            print(str(e).replace(base, ""), e.response.text)
    with c.stream("POST", base + "/lines", data={"k": "v"}, timeout=5) as r:
        r.raise_for_status()
        try:
            r.text
        except httpx.ResponseNotRead as e:
            print(e)
        for line in r.iter_lines():
            print(repr(line))
        try:
            r.read()
        except Exception as e:
            print(type(e).__name__)
    show(c.get(base + "/latin"))
    try:
        c.get(base + "/slow", timeout=0.3)
    except httpx.TimeoutException as e:
        print(type(e).__name__, e)
    try:
        c.get(base + "/cut")
    except httpx.TransportError as e:
        print(type(e).__name__, e)
    try:
        c.get(base + "/hang")
    except httpx.HTTPError as e:
        print(type(e).__name__, e)
    show(c.get(base + "/echo", auth=("me", "wörd"), cookies={"extra": "1"}))
try:
    c.get(base)
except RuntimeError as e:
    print(e)
try:
    httpx.get("http://127.0.0.1:9/")
except httpx.ConnectError as e:
    print(type(e).__name__)
b = httpx.Client(base_url=base + "/echo/", cookies={"s": "x"}, params={"k": "1"}, timeout=httpx.Timeout(3, connect=1))
show(b.get("/sub"))
show(b.get("sub", params={"k": 2, "j": 3}))
show(httpx.get(base + "/echo"))
print(httpx.get(base + "/latin").headers["content-type"], "Content-Type" in httpx.get(base + "/echo").headers)
with httpx.stream("GET", base + "/lines") as r:
    print(len(r.read()), r.status_code)
last = socket.create_connection(("127.0.0.1", port))
last.sendall(b"STOP\r\n\r\n")
last.close()
server.join()
listener.close()
