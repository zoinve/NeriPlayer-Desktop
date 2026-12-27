"""Windows debug client: authenticated metadata, loopback audio, no scrobbling."""
import hashlib
import os
import re
import subprocess
import sys
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path


def samples():
    root = Path(os.environ["LOCALAPPDATA"]) / "moe.ouom.neriplayer.desktop/playback-audio"
    markers = list(root.glob("*/*.ready"))
    if len(markers) != 1:
        raise RuntimeError("Requires a single cached FLAC matching the recent list")
    marker = markers[0]
    version, size, digest, name = marker.read_text().strip().split(":")
    if version != "v2" or not re.fullmatch(marker.stem + r"[\w.-]*\.audio", name):
        raise ValueError("invalid cache marker")
    source = marker.with_name(name)
    data = source.read_bytes()
    if len(data) != int(size) or hashlib.sha256(data).hexdigest() != digest or not data.startswith(b"fLaC"):
        raise ValueError("expected verified FLAC")
    with tempfile.TemporaryDirectory() as tmp:
        mp3 = Path(tmp) / "standard.mp3"
        tone = Path(tmp) / "next.flac"
        ff = ["ffmpeg", "-v", "error", "-nostdin"]
        subprocess.run([*ff, "-i", source, "-map", "0:a:0", "-map_metadata", "-1",
                        "-b:a", "128k", mp3], check=True)
        subprocess.run([*ff, "-f", "lavfi", "-i", "sine=frequency=330:duration=30", tone], check=True)
        return {"/standard.mp3": mp3.read_bytes(), "/lossless.flac": data, "/next.flac": tone.read_bytes()}


class Audio(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_HEAD(self):
        self.do_GET()

    def do_GET(self):
        if self.path == "/offline.flac":
            self.server.seen.add(self.path)
            self.send_error(503)
            return
        data = self.server.audio.get(self.path)
        if not data:
            self.send_error(404)
            return
        span = re.fullmatch(r"bytes=(\d+)-(\d*)", self.headers.get("Range", ""))
        start, end = 0, len(data) - 1
        if span:
            start = int(span[1])
            end = min(end, int(span[2] or end))
            if start > end:
                self.send_error(416)
                return
        self.send_response(206 if span else 200)
        if span:
            self.send_header("Content-Range", f"bytes {start}-{end}/{len(data)}")
        self.send_header("Accept-Ranges", "bytes")
        self.send_header("Content-Length", str(end - start + 1))
        self.send_header("Content-Type", "audio/mpeg" if self.path.endswith("mp3") else "audio/flac")
        self.end_headers()
        if self.command == "GET":
            self.server.seen.add(self.path)
            try:
                self.wfile.write(memoryview(data)[start:end + 1])
            except ConnectionError:
                pass  # decoder cancelled its range


if __name__ == "__main__":
    exe = Path(sys.argv[1]).resolve()
    with ThreadingHTTPServer(("127.0.0.1", 0), Audio) as server:
        server.audio = samples()
        server.seen = set()
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            run = subprocess.run([exe, "--check-netease-stream", str(server.server_port)],
                                 cwd=exe.parent, capture_output=True, timeout=125)
        finally:
            server.shutdown()
        for line in (run.stdout + run.stderr).decode("utf8", "replace").splitlines():
            if line.startswith(("PASS ", "Win32 click", "HTTP ", "thread '", "assertion ", "stream start failed", "Windows test timed out", "  left:", " right:")):
                print(line)
        print("HTTP routes:", sorted(server.seen))
        if run.returncode or b"PASS full queue previous" not in run.stdout or server.seen != set(server.audio) | {"/offline.flac"}:
            sys.exit("Windows streaming regression failed")
