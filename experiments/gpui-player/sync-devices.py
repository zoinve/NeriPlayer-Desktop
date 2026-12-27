"""Drive two native replicas against disposable, authenticated protocol fixtures over SSH."""
import argparse
import base64
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import secrets
import shlex
import subprocess
import threading
from urllib.parse import urlsplit, unquote, parse_qs


def oid(data):
    return hashlib.sha1(data).hexdigest()


def etag(data):
    return '"' + hashlib.sha256(data).hexdigest() + '"'


class Fixture(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def reply(self, code, data=b""):
        self.send_response(code)
        if not isinstance(data, bytes):
            data = json.dumps(data).encode()
            self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.send_header("ETag", etag(data))
        self.end_headers()
        self.wfile.write(data)

    def dispatch(self):
        s = self.server
        if s.offline:
            self.close_connection = True
            return
        u = urlsplit(self.path)
        path = unquote(u.path)
        body = self.rfile.read(int(self.headers.get("Content-Length", 0)))
        auth = self.headers.get("Authorization")
        if path.startswith("/dav/"):
            if auth != "Basic " + base64.b64encode(b"fixture:fixture-secret").decode():
                return self.reply(401)
            if self.command == "LOCK":
                return self.reply(405)
            if self.command == "PROPFIND":
                return self.reply(207, b'<d:multistatus xmlns:d="DAV:"><d:response><d:href>/dav/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response></d:multistatus>')
            if self.command == "PUT":
                data = s.files.get(path)
                if path.endswith(".manifest") and s.conflict:
                    s.conflict = False
                    return self.reply(412)
                if self.headers.get("If-None-Match") == "*":
                    if data is not None:
                        return self.reply(412)
                elif data is None or self.headers.get("If-Match") != etag(data):
                    return self.reply(412)
                s.files[path] = body
                return self.reply(201)
            return self.reply(200, s.files[path]) if path in s.files else self.reply(404)
        if auth != "Bearer fixture":
            return self.reply(401)
        head = s.head
        if path == "/repos/test/library":
            return self.reply(200, dict(default_branch="main", node_id="test"))
        if path.endswith("/git/ref/heads/main"):
            return self.reply(200, dict(object=dict(sha=head)))
        if "/contents/" in path:
            data = s.history[parse_qs(u.query)["ref"][0]].get(path.split("/")[-1])
            return self.reply(200, data) if data is not None else self.reply(404)
        if "/git/commits/" in path:
            ref = path.split("/")[-1]
            return self.reply(200, dict(sha=ref, tree=dict(sha=ref)))
        if "/git/trees/" in path:
            ref = path.split("/")[-1]
            objects = [dict(path=k, type="blob", mode="100644",
                            sha=oid(f"blob {len(v)}\0".encode() + v))
                       for k, v in s.history[ref].items()]
            return self.reply(200, dict(sha=ref, tree=objects, truncated=False))
        if path == "/graphql":
            req = json.loads(body)["variables"]["input"]
            if req["expectedHeadOid"] != head or s.conflict:
                s.conflict = False
                return self.reply(200, dict(errors=[dict(type="STALE_DATA")]))
            files = s.history[head].copy()
            changes = req["fileChanges"]
            for item in changes["additions"]:
                files[item["path"]] = base64.b64decode(item["contents"])
            for item in changes["deletions"]:
                del files[item["path"]]
            s.head = oid(body)
            s.history[s.head] = files
            ack = dict(clientMutationId=req["clientMutationId"],
                       commit=dict(oid=s.head, parents=dict(nodes=[dict(oid=head)])),
                       ref=dict(name="main", prefix="refs/heads/", target=dict(oid=s.head),
                                repository=dict(nameWithOwner="test/library")))
            return self.reply(200, dict(data=dict(createCommitOnBranch=ack)))
        return self.reply(404)

    do_PROPFIND = do_LOCK = do_GET = do_PUT = do_POST = dispatch


def exercise(args, server, provider):
    run = secrets.token_hex(6)
    port = 30000 + secrets.randbelow(20000)

    def client(peer, step, *ids):
        host, work = peer
        cmd = ["ssh", "-o", "ExitOnForwardFailure=yes", "-R",
               f"127.0.0.1:{port}:127.0.0.1:{server.server_port}"]
        if peer == args.arm:
            for opt in args.arm_option:
                cmd += ["-o", opt]
        cmd += [host, shlex.join(["bash", "-s", "--", work, run, str(port), provider, step, *ids])]
        output = subprocess.check_output(cmd, timeout=60, input=rb"""
set -eu
cd "$1"
base=$PWD
mkdir -p "$2/fixture"
cd "$2"
shift 2
systemd-inhibit --list | grep GPUI-test | grep -q block
export XDG_CONFIG_HOME=$PWD/fixture XDG_DATA_HOME=$PWD/fixture/data XDG_CACHE_HOME=$PWD/fixture/cache
export HOME=$PWD/fixture NO_PROXY=127.0.0.1
echo "$(uname -m) $(sha256sum /proc/sys/kernel/random/boot_id | cut -c1-12)"
"$base/probe" --check-sync "$@"
python3 - "$3" <<'PY'
import json, pathlib, sys
raw = pathlib.Path("fixture/NeriPlayer-native/client.json").read_text()
assert "fixture-secret" not in raw
state = json.loads(raw)
p = state["replica"]
assert p["last"] > 0 and p["version"] and p["scope"] and p["device"]
assert p["base"]["playlists"]
keys = set(state["lists"][0][1])
assert keys == set(state["favorites"])
assert all(state["timing"]["songs"][k] == 700 for k in keys)
if sys.argv[1] == "offline":
    assert "netease:43" in keys
PY
""").decode()
        print(provider, host, output.strip().replace("\n", " "), flush=True)
        if step in ("converge", "verify", "pull"):
            assert "upload=false" in output, "unchanged client unexpectedly published"
        return output.split("version=")[-1].strip()

    client(args.arm, "seed", "42")
    client(args.x64, "pull")
    client(args.arm, "race")
    server.offline = True
    before = client(args.x64, "offline", "43")
    server.offline = False
    server.conflict = True
    client(args.arm, "edit", "44")
    assert not server.conflict
    client(args.x64, "recover")
    a = client(args.arm, "converge")
    b = client(args.x64, "converge")
    assert a == b and all("netease:" + k in a for k in ["42", "43", "44"]), (a, b)
    assert before.split()[0] != a.split()[0]
    client(args.x64, "delete")
    a = client(args.arm, "pull")
    b = client(args.x64, "verify")
    assert a == b and "netease:42" not in a.split("recent=")[0] and "netease:42" in a.split("recent=")[1]
    print("PASS", provider, "two devices, restart, offline edits, CAS retry, deletion, matching versions")


def ui(args, server):
    port = 30000 + secrets.randbelow(20000)
    host, work = args.arm
    cmd = ["ssh", "-o", "ExitOnForwardFailure=yes", "-R",
           f"127.0.0.1:{port}:127.0.0.1:{server.server_port}"]
    for opt in args.arm_option:
        cmd += ["-o", opt]
    cmd += [host, f"""set -eu
cd {shlex.quote(work)}
systemd-inhibit --list | grep GPUI-test | grep block
export XDG_CONFIG_HOME=$(mktemp -d "$PWD/ui.XXXXXXXX")
export XDG_DATA_HOME=$XDG_CONFIG_HOME/data XDG_CACHE_HOME=$XDG_CONFIG_HOME/cache
export NERI_DRAG_TEST=$XDG_CONFIG_HOME NERI_SYNC_CAPTURE={port}
timeout 38 python3 - --client
python3 -c 'import json, os, pathlib; raw=(pathlib.Path(os.environ["NERI_DRAG_TEST"])/"drag-fixture.json").read_text(); p=json.loads(raw)["replica"]; assert "fixture-secret" not in raw and p["minutes"]==15 and p["last"]>0 and p["version"]; print("PASS saved UI timer, version and credential isolation")'
"""]
    subprocess.run(cmd, input=Path(__file__).with_name("measure.py").read_bytes(), check=True)
    assert any(k.endswith(".manifest") for k in server.files)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--arm", nargs=2, required=True)
    parser.add_argument("--arm-option", action="append", default=[])
    parser.add_argument("--x64", nargs=2, required=True)
    parser.add_argument("--provider", choices=["webdav", "github", "ui"])
    options = parser.parse_args()
    with ThreadingHTTPServer(("127.0.0.1", 0), Fixture) as service:
        service.offline = service.conflict = False
        service.files = {}
        service.head = oid(b"initial")
        service.history = {service.head: {}}
        threading.Thread(target=service.serve_forever, daemon=True).start()
        try:
            for name in [options.provider] if options.provider else ["webdav", "github"]:
                if name == "ui":
                    ui(options, service)
                else:
                    exercise(options, service, name)
        finally:
            service.shutdown()
