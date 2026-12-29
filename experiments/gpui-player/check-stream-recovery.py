"""Exercise the native player against a loopback range server with an expiring URL."""
import argparse
import http.server
import os
from pathlib import Path
import re
import subprocess
import tempfile
import threading
import wave


def check(executable):
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp)
        for name, seconds in [("signal.wav", 120), ("next.wav", 12)]:
            with wave.open(str(root / name), "wb") as wav:
                wav.setparams((2, 2, 48000, 0, "NONE", ""))
                wav.writeframes(bytes(192000 * seconds))
        data = (root / "signal.wav").read_bytes()
        rejected = threading.Event()
        renewed = threading.Event()

        class Handler(http.server.BaseHTTPRequestHandler):
            def do_GET(self):
                match = re.fullmatch(r"bytes=(\d+)-(\d*)", self.headers.get("Range", ""))
                if not match or self.path not in ("/signal.wav", "/renewed.wav"):
                    return self.send_error(400)
                start = int(match[1])
                end = min(int(match[2] or len(data) - 1), len(data) - 1)
                if self.path == "/signal.wav" and start >= 1024 * 1024:
                    rejected.set()
                    return self.send_error(403)
                if self.path == "/renewed.wav" and rejected.is_set():
                    renewed.set()
                self.send_response(206)
                self.send_header("Accept-Ranges", "bytes")
                self.send_header("Content-Type", "audio/wav")
                self.send_header("Content-Range", f"bytes {start}-{end}/{len(data)}")
                self.send_header("Content-Length", str(end - start + 1))
                self.end_headers()
                self.wfile.write(data[start:end + 1])

        with http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
            threading.Thread(target=server.serve_forever, daemon=True).start()
            env = dict(os.environ, NERI_WIN_TEST_DIR=temp, NERI_STALL_PORT=str(server.server_port),
                       XDG_CONFIG_HOME=temp, XDG_DATA_HOME=temp, XDG_CACHE_HOME=temp)
            env.pop("NERI_TEST_PORT", None)
            try:
                proc = subprocess.run([executable, "--check-client", "signal.wav", "next.wav"],
                                      cwd=root, env=env, stdout=subprocess.PIPE,
                                      stderr=subprocess.STDOUT, timeout=45)
            except subprocess.TimeoutExpired as exc:
                print((exc.stdout or b"").decode(errors="replace"))
                raise
            finally:
                server.shutdown()
            print(proc.stdout.decode(errors="replace"))
            proc.check_returncode()
            assert rejected.is_set() and renewed.is_set()
            assert b"PASS renewed stream" in proc.stdout


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("executable", type=Path)
    args = parser.parse_args()
    check(args.executable.resolve())
