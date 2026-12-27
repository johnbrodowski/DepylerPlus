import socket
import socketserver
import threading


class Echo(socketserver.StreamRequestHandler):
    def handle(self):
        self.wfile.write(self.rfile.readline().upper())


class Server(socketserver.ThreadingMixIn, socketserver.TCPServer):
    daemon_threads = True


class Worker(threading.Thread):
    def run(self):
        pass


def client(port: int, text: str, out: dict[str, str]):
    s = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    s.connect(("127.0.0.1", port))
    s.sendall((text + "\n").encode())
    out[text] = s.recv(100).decode().strip()
    s.close()


# more clients at once than the listen queue holds, all in this program
with Server(("127.0.0.1", 0), Echo) as server:
    port = server.server_address[1]
    threading.Thread(target=server.serve_forever, daemon=True).start()
    out: dict[str, str] = {}
    cs = [threading.Thread(target=client, args=(port, f"m{i}", out)) for i in range(20)]
    for c in cs:
        c.start()
    for c in cs:
        c.join()
    server.shutdown()
print(len(out), sorted(out.items())[:3])

idle = Worker()
idle.name = "w"
idle.daemon = True
print(idle)
print(threading.Thread(name="plain"))
print(str(threading.current_thread()).split(",")[0])
