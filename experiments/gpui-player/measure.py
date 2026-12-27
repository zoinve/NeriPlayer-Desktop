"""Run from a private directory containing the ARM64 `probe` binary."""
import os
from pathlib import Path
import subprocess
import sys
import time
from contextlib import contextmanager

runtime = Path("/run/user") / str(os.getuid())
os.environ.update(XDG_RUNTIME_DIR=str(runtime), DBUS_SESSION_BUS_ADDRESS=f"unix:path={runtime}/bus")
socket = next(path for path in runtime.glob("wayland-*") if path.is_socket())
os.environ["WAYLAND_DISPLAY"] = socket.name

@contextmanager
def portal_fixture():
    """Use the test binary's desktop identity without installing a launcher."""
    path = Path(os.environ.get("XDG_DATA_HOME", Path.home()/".local/share"))/"applications/io.neriplayer.Native.desktop"
    path.parent.mkdir(parents=True, exist_ok=True)
    try:
        stream = path.open("x")
    except FileExistsError:
        yield
        return
    content = f"[Desktop Entry]\nType=Application\nName=NeriPlayer Native\nExec={Path('probe').resolve()} --library\nNoDisplay=true\n"
    try:
        with stream:
            stream.write(content)
        yield
    finally:
        if path.exists() and path.read_text()==content:
            path.unlink()

def check_pointer(args, env):
    """GNOME Wayland: only press after the test window confirms hover."""
    import dbus
    import tempfile
    import threading
    bus = dbus.SessionBus()
    service = "org.gnome.Mutter.RemoteDesktop"
    remote = dbus.Interface(bus.get_object(service, "/org/gnome/Mutter/RemoteDesktop"), service)
    session = dbus.Interface(bus.get_object(service, remote.CreateSession()), service + ".Session")
    with tempfile.TemporaryDirectory() as folder:
        menu = env.get("NERI_MENU_CAPTURE") == "1"
        layout = env.get("NERI_LAYOUT_CAPTURE") == "1"
        keys = env.get("NERI_KEYS_CAPTURE") == "1"
        debug = env.get("NERI_DEBUG_CAPTURE") == "1"
        mods = env.get("NERI_MOD_CAPTURE") == "1"
        look = env.get("NERI_LOOK_CAPTURE") == "1"
        intl = env.get("NERI_INTL_CAPTURE") == "1"
        rank = env.get("NERI_MEDIA_CAPTURE") == "1" and env.get("NERI_HOME_ONLINE") == "1"
        fixture = dict(NERI_LOCAL_DETAIL_CAPTURE="1") if menu else dict(NERI_DRAG_TEST=folder, NERI_LIST_CAPTURE="1")
        if layout or intl or keys or look or debug or mods:
            fixture = dict(NERI_DRAG_TEST=folder)
        if mods:
            fixture["XDG_DATA_HOME"] = folder
        if mods and env.get("NERI_MOD_VIEW") == "login":
            import ssl
            from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
            cert, key = (str(Path(folder)/n) for n in ("test.pem","key.pem"))
            subprocess.run(["openssl","req","-x509","-newkey","rsa:2048","-nodes","-keyout",key,
                            "-out",cert,"-days","1","-subj","/CN=localhost","-addext",
                            "subjectAltName=IP:127.0.0.1"], check=True, stderr=subprocess.DEVNULL)
            class Login(BaseHTTPRequestHandler):
                def log_message(self,*_):
                    pass
                def do_GET(self):
                    if self.path != "/login":
                        self.send_error(404)
                        return
                    self.send_response(200)
                    self.send_header("Content-Type","text/html")
                    self.send_header("Set-Cookie","account=fixture-private-access-7306; Secure; HttpOnly; Path=/login")
                    self.send_header("Set-Cookie","other=unrelated; Secure; HttpOnly; Path=/private")
                    self.send_header("Cache-Control","no-store")
                    self.end_headers()
                    self.wfile.write(b"<title>Test</title>Signed in")
            tls=ThreadingHTTPServer(("127.0.0.1",0),Login)
            ctx=ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
            ctx.load_cert_chain(cert,key)
            tls.socket=ctx.wrap_socket(tls.socket,server_side=True)
            threading.Thread(target=tls.serve_forever,daemon=True).start()
            fixture.update(NERI_WEB_PORT=str(tls.server_port),NERI_WEB_CERT=cert)
        if rank:
            fixture = {}
        proc = subprocess.Popen(args, env=dict(env, **fixture),
                                stdout=subprocess.PIPE, text=True)
        ready, hover, captured = threading.Event(), threading.Event(), threading.Event()
        point = []
        tint = []
        offset = []
        target = threading.Event()
        controls = {}
        def read_output():
            for line in proc.stdout:
                if line.startswith("FORM_READY "):
                    _,name,x,y=line.split()
                    controls[name]=(float(x),float(y))
                    continue
                if line.startswith("TINT_READY "):
                    if not tint:
                        tint.extend(map(float, line.split()[1:]))
                        target.set()
                    continue
                if line.startswith("DRAG_READY "):
                    if not point:
                        point.extend(map(float, line.split()[1:]))
                        ready.set()
                    continue
                print(line, end="")
                if line.startswith("DRAG_HOVER"):
                    hover.set()
                if line.startswith("PASS drag backdrop"):
                    captured.set()
                if line.startswith("MENU_READY "):
                    offset.extend(map(float, line.split()[1:]))
                    captured.set()
                if line.startswith("MENU_HOVER_NEXT"):
                    target.set()
        reader = threading.Thread(target=read_output, daemon=True)
        reader.start()
        try:
            assert ready.wait(20 if rank else 14), "test window not focused"
            session.Start()
            try:
                move = session.NotifyPointerMotionRelative
                move(-5000., -5000.)
                time.sleep(.12)
                move(*point)
                assert hover.wait(2), f"handle not hovered at {point}"
                if debug:
                    import json
                    config = Path(folder) / "drag-fixture.json"
                    for i in range(8):
                        session.NotifyPointerButton(272, True)
                        session.NotifyPointerButton(272, False)
                        time.sleep(.14)
                        if i in (5,6):
                            assert json.loads(config.read_text())["system"]["developer"] == (i == 6)
                elif keys:
                    for button in (272,274):
                        session.NotifyPointerButton(button, True)
                        session.NotifyPointerButton(button, False)
                        time.sleep(.16)
                    import json
                    config = Path(folder) / "drag-fixture.json"
                    assert json.loads(config.read_text())["bindings"]["local"]["toggle_play"] == "MouseMiddle"
                    print("PASS Wayland mouse middle recorded to disk")
                    session.NotifyPointerButton(272, True)
                    session.NotifyPointerButton(272, False)
                    for _ in range(2):
                        time.sleep(.18)
                        session.NotifyKeyboardKeysym(ord("m"), True)
                        session.NotifyKeyboardKeysym(ord("m"), False)
                elif rank or intl or look or mods:
                    session.NotifyPointerButton(272, True)
                    session.NotifyPointerButton(272, False)
                    if mods and env.get("NERI_MOD_VIEW") in ("dialog","embedded","blocks","gallery","standalone","download"):
                        def control(name):
                            for _ in range(100):
                                if name in controls:
                                    return controls[name]
                                time.sleep(.04)
                            raise AssertionError((name,controls))
                        def click(name):
                            x,y=control(name)
                            move(-5000.,-5000.)
                            time.sleep(.05)
                            move(x,y)
                            time.sleep(.08)
                            session.NotifyPointerButton(272,True)
                            session.NotifyPointerButton(272,False)
                            time.sleep(.12)
                        def key(symbol):
                            session.NotifyKeyboardKeysym(symbol,True)
                            session.NotifyKeyboardKeysym(symbol,False)
                            time.sleep(.05)
                        if env.get("NERI_MOD_VIEW")=="download":
                            for name in ("start","cancel-job","retry-job","delete"):
                                click(name)
                            print("PASS Wayland download confirmation, partial progress, cancel, retry and delete clicks")
                        elif env.get("NERI_MOD_VIEW")=="standalone":
                            control("text1")
                            time.sleep(.45)
                            click("pick2-1")
                            click("switch3")
                            click("text1")
                            for c in "la":
                                key(ord(c))
                            control("text2")
                            for c in "ke":
                                key(ord(c))
                            time.sleep(.2)
                            key(0xff0d)
                            time.sleep(.25)
                            key(0xff1b)
                        elif env.get("NERI_MOD_VIEW")=="gallery":
                            import math
                            control("card")
                            time.sleep(.45)
                            before=control("swipe")
                            for n,each in ((7,23),(31,67)):
                                width,step=control(f"axis{n}")
                                assert step==math.ceil(each*(n-1)/width),(n,width,step)
                                print(f"PASS axis n={n} width={width} stride={step}")
                            click("card")
                            time.sleep(.45)
                            assert before==control("swipe"),"transform reflowed list"
                            for dx in (12.,-12.):
                                x,y=control("swipe")
                                move(-5000.,-5000.)
                                time.sleep(.06)
                                move(x,y)
                                time.sleep(.08)
                                session.NotifyPointerButton(272,True)
                                try:
                                    for _ in range(8):
                                        move(dx,0.)
                                        time.sleep(.035)
                                finally:
                                    session.NotifyPointerButton(272,False)
                                time.sleep(.2)
                            click("dots")
                            control("pin")
                            click("disabled")
                            controls.pop("pin",None)
                            move(3.,0.)
                            control("pin")
                            key(0xff1b)
                            time.sleep(.15)
                            controls.pop("pin",None)
                            x,y=control("swipe")
                            move(-5000.,-5000.)
                            time.sleep(.06)
                            move(x,y)
                            time.sleep(.1)
                            assert "pin" not in controls,"Escape left menu open"
                            session.NotifyPointerButton(273,True)
                            session.NotifyPointerButton(273,False)
                            control("pin")
                            click("card")
                            controls.pop("pin",None)
                            move(3.,0.)
                            time.sleep(.12)
                            assert "pin" not in controls,"outside press left menu open"
                            click("dots")
                            control("pin")
                            assert before==control("swipe"),"menu reflowed list"
                            print("PASS transformed hit, stable list, floating menu disabled item, Escape, right-click and outside press")
                            click("pin")
                        elif env.get("NERI_MOD_VIEW")=="blocks":
                            control("card")
                            time.sleep(.45)
                            for name in ("card","more2","more3"):
                                click(name)
                        elif env.get("NERI_MOD_VIEW")=="embedded":
                            click("pick2-1")
                            click("run1-0")
                            click("text3")
                            for c in "lake":
                                key(ord(c))
                            click("ok")
                            control("switch0")
                            key(0xff1b)
                            click("run0-0")
                            click("more2")
                            click("retry")
                            click("card")
                        else:
                            control("ok")
                            key(0xff1b)
                            click("item1")
                            click("text0")
                            for c in "gpui":
                                key(ord(c))
                            for name in ("switch1","pick2-1","slider3","pick4-1"):
                                click(name)
                            assert "button0" not in controls
                            click("pick4-0")
                            click("pick4-2")
                            click("button0")
                            click("progress")
                    elif mods and env.get("NERI_MOD_VIEW") not in ("page", "manage","qr"):
                        assert target.wait(17), "mod action not rendered"
                        move(tint[0]-point[0], tint[1]-point[1])
                        time.sleep(.14)
                        session.NotifyPointerButton(272, True)
                        session.NotifyPointerButton(272, False)
                    if look:
                        assert target.wait(2), "tint slider not rendered"
                        time.sleep(.55)
                        x,y,w = tint
                        move(x+w*.4-point[0], y-point[1])
                        time.sleep(.12)
                        session.NotifyPointerButton(272, True)
                        try:
                            for _ in range(6 if env.get("NERI_GLASS_CAPTURE") else 5):
                                move(w*.05, 0.)
                                time.sleep(.045)
                        finally:
                            session.NotifyPointerButton(272, False)
                elif layout:
                    session.NotifyPointerButton(272, True)
                    try:
                        for _ in range(5):
                            move(0., -7.6)
                            time.sleep(.05)
                    finally:
                        session.NotifyPointerButton(272, False)
                elif menu:
                    session.NotifyPointerButton(273, True)
                    session.NotifyPointerButton(273, False)
                    assert captured.wait(3), "menu backdrop missing"
                    move(*offset)
                    assert target.wait(2), "play next not hovered"
                    if env.get("NERI_UP_CAPTURE") == "1":
                        session.NotifyKeyboardKeysym(0xff1b, True)
                        session.NotifyKeyboardKeysym(0xff1b, False)
                    else:
                        session.NotifyPointerButton(272, True)
                        session.NotifyPointerButton(272, False)
                else:
                    session.NotifyPointerButton(272, True)
                    try:
                        for _ in range(17):
                            time.sleep(.025)
                            move(0., 8.)
                        assert captured.wait(3), "missing glass frame"
                        time.sleep(.15)
                    finally:
                        session.NotifyPointerButton(272, False)
            finally:
                session.Stop()
            assert proc.wait(timeout=26 if layout or rank or intl or mods else 12) == 0
            if mods and env.get("NERI_MOD_VIEW") in ("play","login"):
                if env.get("NERI_MOD_VIEW") == "login":
                    tls.shutdown()
                    tls.server_close()
                secure = Path(folder)/"NeriPlayer"/"secure"
                assert secure.is_dir()
                assert all(b"fixture-private-access-7306" not in f.read_bytes() for f in Path(folder).rglob("*") if f.is_file())
                print("PASS isolated encrypted storage, no plaintext fixture token")
                restart_env = dict(env, **fixture, NERI_MOD_RESTART="1")
                # Reopen the same mod store without replaying the shared room fixture.
                restart_env.pop("NERI_TEST_PORT")
                restarted = subprocess.run(args, env=restart_env, stdout=subprocess.PIPE, text=True, check=True, timeout=18)
                assert "PASS logout removed" in restarted.stdout
                for line in restarted.stdout.splitlines():
                    if line.startswith(("PASS fresh process", "PASS logout")):
                        print(line)
            if debug:
                prefs = json.loads(config.read_text())
                assert prefs["download_parallelism"] == 3
                assert all(prefs["system"][key] for key in ("direct","logging","developer","economy"))
                log = (Path(folder)/"diagnostics"/"client.log").read_text()
                assert log.count("HTTP ") >= 2 and "MateBook" not in log
                print("PASS six taps locked, seven unlock, eight enter, persisted settings and sanitized log")
            if look:
                import json
                prefs = json.loads((Path(folder) / "drag-fixture.json").read_text())["appearance"]
                if env.get("NERI_GLASS_CAPTURE"):
                    assert (prefs["zoom"], prefs["glass"], prefs["radius"], prefs["icon"]) == (90,True,48,"wave")
                    print("PASS Wayland zoom, icon, glass radius persisted")
                else:
                    assert prefs["color"] == 2 and prefs["text"] == 105 and abs(prefs["strength"] - 65) <= 1
                    print("PASS Wayland teal click and appearance settings persisted", prefs["mode"])
                assert prefs["mode"] == ("Light" if env.get("NERI_LIGHT") else "Dark")
            if intl:
                import json
                state = json.loads((Path(folder) / "drag-fixture.json").read_text())
                assert state["international"] and "album" in state["home_hidden"]
                assert state["home_order"]["international"] == ["spotlight","feed","continue","library"]
                print("PASS Wayland album visibility click and international preferences saved")
            if rank:
                print("PASS Wayland original rank click")
            if layout:
                import json
                state = json.loads((Path(folder) / "drag-fixture.json").read_text())
                assert state["home_order"]["domestic"] == ["continue","radar","trending","recommended","bilibili","library"]
                print("PASS Wayland home layout drag and saved domestic order")
        finally:
            if proc.poll() is None:
                proc.kill()
                proc.wait()
            reader.join()

def check_media():
    """Exercise the real desktop session without reusing the user's config."""
    import tempfile
    import json
    name = "org.mpris.MediaPlayer2.neri_player"
    path = "/org/mpris/MediaPlayer2"
    interface = "org.mpris.MediaPlayer2.Player"
    def bus(*args):
        return subprocess.check_output(["busctl", "--user", *args], text=True).strip()
    def get(prop):
        return bus("get-property", name, path, interface, prop)
    def call(method, *args):
        bus("call", name, path, interface, method, *args)
        time.sleep(.24)
    assert name not in bus("list"), "another player is already registered"
    with tempfile.TemporaryDirectory() as directory:
        proc = subprocess.Popen(["./probe", "--library", "A.flac", "B.flac"],
                               env=dict(os.environ, XDG_CONFIG_HOME=directory))
        try:
            config = Path(directory)/"NeriPlayer-native"/"client.json"
            for _ in range(100):
                if config.exists() and name in bus("list"):
                    break
                assert proc.poll() is None
                time.sleep(.05)
            assert bus("call", "org.freedesktop.DBus", "/org/freedesktop/DBus",
                       "org.freedesktop.DBus", "GetConnectionUnixProcessID", "s", name) == f"u {proc.pid}"
            call("Play")
            assert "Playing" in get("PlaybackStatus") and "Morning" in get("Metadata")
            item = next(line.split()[0] for line in bus("list").splitlines()
                        if line.startswith(f"org.kde.StatusNotifierItem-{proc.pid}-"))
            tray = (item, "/StatusNotifierItem", "org.kde.StatusNotifierItem")
            assert "NeriPlayer" in bus("get-property", *tray, "Title")
            bus("call", *tray, "SecondaryActivate", "ii", "0", "0")
            time.sleep(.25)
            assert "Paused" in get("PlaybackStatus")
            old = json.loads(config.read_text())["volume"]
            bus("call", *tray, "Scroll", "is", "120", "vertical")
            time.sleep(.25)
            assert json.loads(config.read_text())["volume"] == old+5
            print("PASS StatusNotifierItem title, middle-click pause and volume scroll")
            call("Play")
            call("Pause")
            assert "Paused" in get("PlaybackStatus")
            call("Play")
            call("Seek", "x", "3000000")
            assert int(get("Position").split()[1]) >= 3000000
            call("Next")
            assert "Sunset" in get("Metadata")
            call("Previous")
            assert "Morning" in get("Metadata")
            bus("set-property",name,path,interface,"Volume","d","0.08")
            time.sleep(.25)
            assert json.loads(config.read_text())["volume"] == 8
            call("Seek", "x", "4000000")
            call("Pause")
            bus("call",name,path,"org.mpris.MediaPlayer2","Quit")
            assert proc.wait(timeout=4)==0
            print("PASS MPRIS metadata play pause seek next previous volume quit")
            saved=json.loads((config.parent/"queue.json").read_text())
            assert saved["position"]>=4000 and len(saved["tracks"])==2
            proc=subprocess.Popen(["./probe"],env=dict(os.environ,XDG_CONFIG_HOME=directory))
            for _ in range(100):
                if name in bus("list"):
                    break
                assert proc.poll() is None
                time.sleep(.05)
            assert bus("call","org.freedesktop.DBus","/org/freedesktop/DBus",
                       "org.freedesktop.DBus","GetConnectionUnixProcessID","s",name)==f"u {proc.pid}"
            assert "Playing" not in get("PlaybackStatus")
            call("Play")
            pos=int(get("Position").split()[1])//1000
            assert "Morning" in get("Metadata") and abs(saved["position"]-pos)<1000,(saved["position"],pos)
            call("Next")
            assert "Sunset" in get("Metadata")
            bus("call",name,path,"org.mpris.MediaPlayer2","Quit")
            assert proc.wait(timeout=4)==0
            print(f"PASS restart idle -> resume {saved['position']}ms at {pos}ms -> next track")
        finally:
            if proc.poll() is None:
                proc.terminate()
                proc.wait(timeout=4)

if sys.argv[1:] == ["--media"]:
    check_media()
    sys.exit()

def check_audio(path, stream=False):
    mode = "--check-stream" if stream else "--check"
    with subprocess.Popen(["./probe", mode, path], stdout=subprocess.PIPE, text=True) as proc:
        root = Path("/proc") / str(proc.pid)
        samples = []
        for line in proc.stdout:
            print(line.strip(), flush=True)
            if not line.startswith("check "):
                continue
            sample = dict(field.split("=") for field in line.split()[2:])
            samples.append(sample)
            if len(samples) == 4:
                cpu = sum(int(v) for v in (root / "stat").read_text().rsplit(")",1)[1].split()[11:13])
                start = time.monotonic()
                time.sleep(11)
                end_cpu = sum(int(v) for v in (root / "stat").read_text().rsplit(")",1)[1].split()[11:13])
                print("CPU%",round((end_cpu-cpu)*100/os.sysconf("SC_CLK_TCK")/(time.monotonic()-start),1))
                print([v for v in (root / "smaps_rollup").read_text().splitlines()
                       if v.startswith(("Pss:", "SwapPss:"))])
        assert proc.wait() == 0 and len(samples) == 5
        a,b,c,d,e = (float(s["pos"]) for s in samples)
        assert a > 0.4 and abs(a-b) < 0.15 and c-b > 0.7, samples
        target = 120 if stream else 10
        assert target + 0.5 < d < target + 1.4 and 11.7 < e-d < 12.3, samples
        assert float(samples[-1]["peak"]) > 0, samples
        assert [s["playing"] for s in samples] == ["true","false","true","true","true"]
        print("PASS playback, pause, resume, seek, PCM level")

def check_stream():
    import http.server
    import re
    import threading
    path = Path("signal.wav")
    size = path.stat().st_size
    download_attempts = []
    media_hits = []
    media_errors = []
    peers = []
    requests = []
    started = time.monotonic()

    room = {"left": 0}
    class Handler(http.server.BaseHTTPRequestHandler):
        def room_response(self, **data):
            import json
            body = json.dumps(dict(ok=True, **data)).encode()
            self.send_response(200)
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def do_POST(self):
            import json
            payload = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            if self.path in ("/api/rooms", "/api/rooms/ABC123/join"):
                assert payload["nickname"] in ("fixture", "realtime")
                room.update(live=payload["nickname"] == "realtime", sockets=0)
                if self.path == "/api/rooms":
                    assert not payload["initialSnapshot"]["settings"]["shareAudioLinks"]
                room.update(reads=0, paused=False)
                return self.room_response(roomId="ABC123", token="mock-token")
            assert self.headers["Authorization"] == "Bearer mock-token"
            if self.path == "/api/rooms/ABC123/control":
                assert payload["type"] in ("PAUSE", "REQUEST_PAUSE")
                room["paused"] = True
            else:
                assert self.path == "/api/rooms/ABC123/leave"
                room["left"] += 1
            self.room_response()

        def do_PROPFIND(self):
            assert self.path == "/backup/" and self.headers["Depth"] == "0"
            self.rfile.read(int(self.headers.get("Content-Length", "0")))
            body = (b'<d:multistatus xmlns:d="DAV:"><d:response><d:href>/backup/</d:href>'
                    b'<d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop>'
                    b'<d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response></d:multistatus>')
            self.send_response(207)
            self.send_header("Content-Type","application/xml")
            self.send_header("Content-Length",str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def websocket(self):
            import base64, hashlib, json, struct
            if not room["live"]:
                return self.send_error(404)
            key = self.headers["Sec-WebSocket-Key"]
            accept = hashlib.sha1((key+"258EAFA5-E914-47DA-95CA-C5AB0DC85B11").encode()).digest()
            self.wfile.write(b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n"
                             b"Connection: Upgrade\r\nSec-WebSocket-Accept: " +
                             base64.b64encode(accept) + b"\r\n\r\n")
            room["sockets"] += 1
            def receive():
                header, length = self.rfile.read(2)
                assert header == 129 and 128 <= length < 254
                mask = self.rfile.read(4)
                raw = self.rfile.read(length-128)
                return json.loads(bytes(b ^ mask[i % 4] for i,b in enumerate(raw)))["type"]

            def push(version, index):
                a = dict(channelId="netease", audioId="42", stableKey="netease:42", name="A", artist="")
                b = dict(channelId="bilibili", audioId="BV42", subAudioId="123",
                         stableKey="bilibili:BV42:123", name="B", artist="")
                unknown = dict(a, channelId="local", audioId="/tmp/test", stableKey="local:/tmp/test")
                state = dict(roomId="ABC123", version=version, queue=[a,unknown,b,a], currentIndex=index)
                data = json.dumps(dict(type="state", state=state, expectedPositionMs=2400)).encode()
                self.wfile.write(b"\x81\x7e"+struct.pack(">H",len(data))+data)
            assert receive() == "HEARTBEAT"
            if room["sockets"] == 1:
                push(5, 0)
                assert receive() == "PAUSE"
                self.wfile.write(b"\x88\x00")
            else:
                push(4, 0)
                push(6, 2)
                self.rfile.read(1)

        def do_GET(self):
            if self.path.startswith("/media/"):
                name=self.path.removeprefix("/media/")
                media_hits.append(name)
                h=self.headers
                moved=self.server is not server
                kind=h.get("X-Kind")
                if (name in ("revoked","forbidden") or self.server is peers[1]
                    or h.get("Host")!=f"127.0.0.1:{self.server.server_port}"
                    or "X-Bad" in h or "X-Huge" in h
                    or h.get("Referer")!="https://fixture.example/"
                    or h.get("Cookie")!=(None if moved else "fixture=1")
                    or h.get("Authorization")!=(None if moved else "Bearer fixture")
                    or kind not in ("play","download")
                    or (kind=="play" and (not h.get("Range") or h["Range"]=="bytes=1-2"))
                    or (kind=="download" and "Range" in h)):
                    media_errors.append(name)
                    return self.send_error(403)
                if moved:
                    if name!="final-"+kind:
                        media_errors.append(name)
                        return self.send_error(400)
                    self.path="/signal.wav" if kind=="play" else "/download.wav"
                else:
                    dest={
                        "blocked":f"http://127.0.0.1:{peers[1].server_port}/media/forbidden",
                        "loop":"loop",
                        "scheme":"file:///media/forbidden",
                        "userinfo":f"http://test@127.0.0.1:{server.server_port}/media/forbidden",
                        kind:"same-"+kind,
                        "same-"+kind:f"http://127.0.0.1:{peers[0].server_port}/media/final-{kind}",
                    }.get(name)
                    if not dest:
                        media_errors.append(name)
                        return self.send_error(400)
                    self.send_response(307 if name==kind else 302)
                    self.send_header("Location",dest)
                    self.send_header("Set-Cookie","unexpected=fixture")
                    self.send_header("Content-Length","0")
                    self.end_headers()
                    return
            if self.path == "/download.wav":
                data=Path("signal.wav").read_bytes()
                attempt=len(download_attempts)
                download_attempts.append(0)
                self.send_response(200)
                self.send_header("Content-Type","audio/wav")
                self.send_header("Content-Length",str(len(data)))
                self.end_headers()
                chunk=max(1,len(data)//40)
                try:
                    for i in range(0,len(data),chunk):
                        self.wfile.write(data[i:i+chunk])
                        download_attempts[attempt]+=len(data[i:i+chunk])
                        time.sleep(.035)
                except (BrokenPipeError,ConnectionResetError):
                    pass
                return
            if self.path == "/art.png":
                art=Path("B.png").read_bytes()
                self.send_response(200)
                self.send_header("Content-Type","image/png")
                self.send_header("Content-Length",str(len(art)))
                self.end_headers()
                self.wfile.write(art)
                return
            if self.path.startswith("/probe/"):
                self.send_response(503 if self.path.endswith("/1") else 200)
                self.send_header("Content-Length","0")
                self.end_headers()
                return
            if self.path == "/api/rooms/ABC123/ws?token=mock-token":
                return self.websocket()
            if self.path == "/api/rooms/ABC123/state":
                assert self.headers["Authorization"] == "Bearer mock-token"
                if room["live"]:
                    return self.room_response(state=dict(roomId="ABC123",version=4))
                room["reads"] += 1
                version = [2, 1, 3][min(room["reads"], 3)-1]
                return self.room_response(state=dict(roomId="ABC123", version=version),
                                          expectedPositionMs=0 if version == 1 else 1700 if room["paused"] else 850)
            if self.path.startswith("/backup/"):
                import base64
                assert self.headers.get("Authorization") == "Basic " + base64.b64encode(b"fixture:test").decode()
                if self.path != "/backup/neriplayer-sync.json":
                    self.send_error(404)
                    return
                body=b'{"version":"2.0","playlists":[{"id":-1001,"name":"Likes","songs":[{"id":99,"name":"Test","channelId":"netease"}]}]}'
                self.send_response(200)
                self.send_header("Content-Length",str(len(body)))
                self.end_headers()
                self.wfile.write(body)
                return
            if self.path.startswith("/rest/"):
                import json, urllib.parse
                url = urllib.parse.urlsplit(self.path)
                args = urllib.parse.parse_qs(url.query)
                assert args.get("u") == ["fixture"] and args.get("t") and args.get("s")
                method = url.path.split("/")[-1].split(".")[0]
                data = {"status":"ok","version":"1.16.1"}
                if method=="getPlaylists":
                    data["playlists"]={"playlist":[{"id":"test-list","name":"Test"}]}
                elif method=="getPlaylist":
                    assert args["id"]==["test-list"]
                    data["playlist"]={"id":"test-list","entry":[{"id":str(i),"title":str(i),"duration":15} for i in (1,2)]}
                else:
                    assert method=="ping"
                body=json.dumps({"subsonic-response":data}).encode()
                self.send_response(200)
                self.send_header("Content-Type","application/json")
                self.send_header("Content-Length",str(len(body)))
                self.end_headers()
                self.wfile.write(body)
                return
            match = re.fullmatch(r"bytes=(\d+)-(\d*)", self.headers.get("Range", ""))
            if self.path != "/signal.wav" or not match:
                return self.send_error(400)
            first = int(match[1])
            last = min(int(match[2] or size - 1), size - 1)
            if first > last:
                return self.send_error(416)
            requests.append((time.monotonic() - started, first, last))
            self.send_response(206)
            self.send_header("Accept-Ranges", "bytes")
            self.send_header("Content-Type", "audio/wav")
            self.send_header("Content-Range", f"bytes {first}-{last}/{size}")
            self.send_header("Content-Length", str(last - first + 1))
            self.end_headers()
            with path.open("rb") as src:
                src.seek(first)
                self.wfile.write(src.read(last - first + 1))

        def log_message(self, *args):
            pass

    with http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            if sys.argv[1:] == ["--client"]:
                args = ["./probe", "--check-client", "A.flac", "B.flac"]
                env = dict(os.environ, NERI_TEST_PORT=str(server.server_port))
                media=env.get("NERI_MOD_VIEW") if env.get("NERI_MOD_CAPTURE")=="1" else None
                if media in ("play","download"):
                    for _ in range(2):
                        peer=http.server.ThreadingHTTPServer(("127.0.0.1",0),Handler)
                        peers.append(peer)
                        threading.Thread(target=peer.serve_forever,daemon=True).start()
                    env["NERI_WEB_PORT"]=str(peers[0].server_port)
                if env.get("NERI_KEYS_CAPTURE") == "1":
                    with portal_fixture():
                        check_pointer(args, env)
                elif any(env.get(k) == "1" for k in ("NERI_POINTER_CAPTURE","NERI_MENU_CAPTURE","NERI_LAYOUT_CAPTURE","NERI_INTL_CAPTURE","NERI_LOOK_CAPTURE","NERI_DEBUG_CAPTURE","NERI_MOD_CAPTURE")) or (env.get("NERI_MEDIA_CAPTURE") == "1" and env.get("NERI_HOME_ONLINE") == "1"):
                    check_pointer(args, env)
                else:
                    subprocess.run(args, env=env, check=True, timeout=24)
                assert requests
                if peers:
                    assert not media_errors,media_errors
                    finals=media_hits.count("final-"+media)
                    assert finals>=2 and media_hits.count(media)>=finals and media_hits.count("same-"+media)>=finals,media_hits
                    print("PASS media managed headers, same-origin auth, cross-port credential isolation",media,finals)
                if env.get("NERI_MOD_VIEW")=="download":
                    assert media_hits.count("loop")==12 and all(media_hits.count(n)==2 for n in ("blocked","scheme","userinfo")),media_hits
                    print("PASS undeclared port untouched, non-HTTP and userinfo refused, five redirects max per attempt")
                    assert len(download_attempts)==2 and 0<download_attempts[0]<size and download_attempts[1]==size, download_attempts
                    print("PASS cancelled and retried transfers, bytes:",download_attempts)
                assert room["left"] == 3 and room["sockets"] == 2
                yt = "NERI_YT_LIBRARY_CAPTURE" in env
                quality = "NERI_QUALITY_TEST" in env
                assert sum(a == 0 for _,a,_ in requests) == 3 + int(yt) + int(quality) + 2*int(env.get("NERI_MOD_VIEW")=="play")
                print("PASS exact stream opens: two selections, one room transition" +
                      (", sandbox selection and radio" if env.get("NERI_MOD_VIEW")=="play" else "") +
                      (", one YouTube library selection" if yt else "") +
                      (", one quality replacement" if quality else ""))
                return
            check_audio(f"http://127.0.0.1:{server.server_port}/signal.wav", stream=True)
        finally:
            for peer in peers:
                peer.shutdown()
                peer.server_close()
            server.shutdown()
            print("ranges", [(round(t, 2), a, b) for t, a, b in requests])
    requested = sum(b - a + 1 for _, a, b in requests)
    assert requested < size and requests[0][1] == 0
    # The fixture has 60 seconds of stereo PCM left at the seek point.
    seek_byte = size - 60 * 48000 * 2 * 2
    assert any(t >= 3 and a <= seek_byte <= b for t, a, b in requests)
    print("PASS HTTP 206 requests", len(requests), "bytes", requested, "of", size)

def check_lan():
    """Two native processes; only the host is passed a music file."""
    import re
    import tempfile
    import shutil
    with tempfile.TemporaryDirectory() as directory:
        work = Path(directory)
        clients = {}
        logs = {}
        try:
            for role in ("guest", "host"):
                args = [str(Path("probe").resolve()), "--check-client"]
                if role == "host":
                    args.extend(str(Path(name).resolve()) for name in ("A.flac","B.flac"))
                logs[role] = (work / (role+".log")).open("w+")
                clients[role] = subprocess.Popen(args, cwd=work,
                    env=dict(os.environ, NERI_LAN_ROLE=role, XDG_CONFIG_HOME=str(work/role)),
                    stdout=logs[role], stderr=subprocess.STDOUT)
            deadline = time.monotonic()+36
            for client in clients.values():
                assert client.wait(timeout=max(0,deadline-time.monotonic())) == 0
        finally:
            output = {}
            for role, client in clients.items():
                if client.poll() is None:
                    client.kill()
                    client.wait()
                logs[role].seek(0)
                output[role] = logs[role].read()
                logs[role].close()
                print(role, output[role][-6000:], flush=True)
        assert "mDNS discovered room" in output["guest"]
        assert "denied guest resume" in output["guest"]
        assert "denied guest queue removal" in output["guest"]
        assert "host edited while guest offline" in output["host"]
        assert "guest reconnected and restored paused queue" in output["guest"]
        assert "verified %d bytes" % Path("B.flac").stat().st_size in output["guest"]
        snapshots = [re.findall(r"queue rev=(\d+) current=(\d+) digest=(\w+)",output[r]) for r in ("host","guest")]
        assert snapshots[0]==snapshots[1] and [int(row[0]) for row in snapshots[0]]==[1,2,4,5,6],snapshots
        print("PASS LAN matching queue hashes at revisions 1 2 4 5 6")
        assert "verified %d bytes" % Path("A.flac").stat().st_size in output["guest"]
        positions = []
        for role, text in output.items():
            if "NERI_LAN_LARGE" in os.environ:
                sizes = re.findall(r"receiving chunked snapshot (\d+) bytes",text)
                assert len(sizes)>=5 and min(map(int,sizes))>65536, sizes
                print("PASS LAN",role,len(sizes),"chunked snapshots up to",max(map(int,sizes)),"bytes")
            assert text.count("LAN PLAY rev=") >= 2
            assert "seek: Audio error:" not in text
            assert 0 < int(re.search(r"playing decoder at (\d+) ms", text).group(1)) < 5000
            assert "left and restored" in text and "LAN error" not in text
            positions.append(int(re.search(r"paused at (\d+) ms", text).group(1)))
            screenshot = f"lan-{role}.png"
            shutil.copyfile(work/screenshot, screenshot)
        delta = abs(positions[0]-positions[1])
        assert delta < 150, positions
        print("PASS LAN two independent GPUI decoders, pause delta",delta,"ms")

if sys.argv[1:] == ["--lan"]:
    check_lan()
    sys.exit()
if sys.argv[1:] in (["--stream"], ["--client"]):
    check_stream()
    sys.exit()
if len(sys.argv) == 2:
    check_audio(sys.argv[1])
    sys.exit()

with subprocess.Popen(["./probe", "--benchmark"], stdout=subprocess.PIPE, text=True) as p:
    try:
        print(p.stdout.readline().strip(), flush=True)
        root = Path("/proc") / str(p.pid)
        start = time.monotonic()
        for section in range(4):
            def sample():
                stat = (root / "stat").read_text().rsplit(")", 1)[1].split()
                return time.monotonic(), int(stat[11]) + int(stat[12])
            time.sleep(max(0, start + section * 16 + 4 - time.monotonic()))
            t, cpu = sample()
            time.sleep(11.8)
            end, final = sample()
            memory = {line.split(":")[0]: int(line.split()[1]) for line in
                      (root / "smaps_rollup").read_text().splitlines()
                      if line.startswith(("Pss:", "SwapPss:"))}
            print(p.stdout.readline().strip(), "CPU%", round((final-cpu)*100/os.sysconf("SC_CLK_TCK")/(end-t),1),
                  "MiB", {k: round(v/1024,1) for k,v in memory.items()}, flush=True)
        p.wait(timeout=5)
    finally:
        if p.poll() is None:
            p.terminate()
