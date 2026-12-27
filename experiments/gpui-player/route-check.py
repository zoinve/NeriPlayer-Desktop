"""Run alongside probe on each Linux test device. Only loopback traffic."""
import collections
import os
import pathlib
import platform
import socketserver
import ssl
import struct
import subprocess
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

hits = collections.Counter()
host = b"native-route.test"


class Local(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_GET(self):
        name = self.server.role
        if name == "proxy":
            assert self.path == f"http://native-route.test:{origin}/probe"
        else:
            assert self.path == "/probe" and self.headers["Host"] == f"native-route.test:{origin}"
        hits[name] += 1
        self.send_response(200)
        self.end_headers()
        self.wfile.write(name.encode())

    def do_POST(self):
        assert self.headers["Content-Type"] == "application/dns-message"
        q = self.rfile.read(int(self.headers["Content-Length"]))
        assert q[12:-4] == b"\x0cnative-route\x04test\x00"
        t, cls = struct.unpack("!HH", q[-4:])
        assert cls == 1 and t in (1, 28)
        if self.path == "/fail":
            hits["503"] += 1
            self.send_error(503)
            return
        assert self.path == "/dns-query"
        hits["A" if t == 1 else "AAAA"] += 1
        answer = b"\xc0\x0c" + struct.pack("!HHIH", 1, 1, 60, 4) + b"\x7f\0\0\1" if t == 1 else b""
        self.send_response(200)
        self.send_header("Content-Type", "application/dns-message")
        self.end_headers()
        self.wfile.write(q[:2] + struct.pack("!HHHHH", 0x8180, 1, bool(answer), 0, 0) + q[12:] + answer)


class Socks(socketserver.StreamRequestHandler):
    def handle(self):
        assert self.rfile.read(3) == b"\5\1\0"
        self.wfile.write(b"\5\0")
        assert self.rfile.read(4) == b"\5\1\0\3"
        assert self.rfile.read(self.rfile.read(1)[0]) == host
        assert self.rfile.read(2) == struct.pack("!H", origin)
        self.wfile.write(b"\5\0\0\1\x7f\0\0\1\0\0")
        assert self.rfile.readline().startswith(b"GET /probe ")
        while self.rfile.readline() not in (b"\r\n", b""):
            pass
        hits["socks"] += 1
        self.wfile.write(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nsocks")


class Drop(socketserver.BaseRequestHandler):
    def handle(self):
        hits["drop"] += 1
        self.request.close()


def serve(role, handler=Local):
    cls = ThreadingHTTPServer if handler == Local else socketserver.ThreadingTCPServer
    server = cls(("127.0.0.1", 0), handler)
    server.role = role
    if role == "dns":
        context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        context.load_cert_chain("cert.pem", "key.pem")
        server.socket = context.wrap_socket(server.socket, server_side=True)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server.server_address[1]


probe = pathlib.Path("probe").resolve()
with tempfile.TemporaryDirectory() as work:
    os.chdir(work)
    subprocess.run(["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes",
                    "-keyout", "key.pem", "-out", "cert.pem", "-days", "1",
                    "-subj", "/CN=localhost", "-addext", "subjectAltName=IP:127.0.0.1"],
                   check=True, stderr=subprocess.DEVNULL)
    env = {k: v for k, v in os.environ.items() if not k.lower().endswith("_proxy")}
    env.update(SSL_CERT_FILE=f"{work}/cert.pem", XDG_CONFIG_HOME=f"{work}/fixture")
    origin = serve("direct")
    ports = [origin, serve("dns"), serve("proxy"), serve("socks", Socks), serve("drop", Drop)]
    for stage in ("save", "reload"):
        subprocess.run([probe, "--check-route", stage, *map(str, ports)], env=env, check=True, timeout=25)
    print(platform.machine(), dict(hits), flush=True)
    assert hits["proxy"] == hits["socks"] == 1 and hits["drop"] > 0
    assert hits["direct"] == 4 and hits["A"] == hits["AAAA"] == 3 and hits["503"] >= 2
    print("PASS proxy request targets, TLS A/AAAA, DNS caching, direct fallback and 503 recovery")
