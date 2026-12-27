"""Run with Python winrt-Windows.Media.Control, winrt-Windows.Foundation.Collections and Pillow."""
import asyncio
import ctypes as c
from ctypes import wintypes as w
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import wave
from PIL import ImageGrab
from winrt.windows.media.control import GlobalSystemMediaTransportControlsSessionManager as Manager

user = c.windll.user32
user.SetProcessDPIAware()
user.SetWindowPos.argtypes = [w.HWND, w.HWND, c.c_int, c.c_int, c.c_int, c.c_int, w.UINT]
TRAY = 0x8000 + 0x431
F23 = 0x86
exe = Path(sys.argv[1]).resolve()
output = Path(sys.argv[2]).resolve()
output.mkdir(exist_ok=True)


class Icon(c.Structure):
    _fields_ = [("size", w.DWORD), ("hwnd", w.HWND), ("id", w.UINT), ("guid", c.c_byte * 16)]


def tray(hwnd):
    icon = Icon(c.sizeof(Icon), hwnd, 1)
    return c.windll.shell32.Shell_NotifyIconGetRect(c.byref(icon), c.byref(w.RECT())) == 0


def window(pid):
    found = []

    @c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
    def enum(h, _):
        owner = w.DWORD()
        user.GetWindowThreadProcessId(h, c.byref(owner))
        title = c.create_unicode_buffer(128)
        user.GetWindowTextW(h, title, 128)
        if owner.value == pid and (title.value == "NeriPlayer" or user.IsWindowVisible(h) and tray(h)):
            found.append(h)
        return True

    user.EnumWindows(enum, 0)
    return next(iter(found), None)


async def until(label, predicate):
    for _ in range(200 if label == "GPUI HWND" else 90):
        result = predicate()
        if result:
            print("PASS", label, flush=True)
            return result
        await asyncio.sleep(.1)
    raise AssertionError(label)


def available():
    if not user.RegisterHotKey(None, 21, 0, F23):
        return False
    user.UnregisterHotKey(None, 21)
    return True


async def session(manager, name):
    for _ in range(70):
        for item in manager.get_sessions():
            if (await item.try_get_media_properties_async()).title == name:
                print("PASS SMTC metadata", name, flush=True)
                return item
        await asyncio.sleep(.1)
    raise AssertionError("missing SMTC test title")


async def check(root, restart):
    args = [exe]
    if not restart:
        args.append("--library")
        args.extend(root.glob("*.wav"))
    assert available(), "F23 unavailable before launch"
    log = output / f"desktop-{restart}.log"
    with log.open("wb") as stream:
        env = dict(os.environ, NERI_WIN_TEST_DIR=str(root))
        env.pop("NERI_ASSETS", None)
        env["PATH"] = os.pathsep.join([os.environ["SystemRoot"] + r"\System32", os.environ["SystemRoot"]])
        p = subprocess.Popen(args, cwd=output, env=env,
                             stdout=stream, stderr=stream)
    try:
        h = await until("GPUI HWND", lambda: window(p.pid))
        await until("Shell_NotifyIconGetRect", lambda: tray(h))
        await until("F23 registered", lambda: not available())
        await asyncio.sleep(.8)
        if not restart:
            for width, height in [(860, 600), (1410, 865)]:
                assert user.SetWindowPos(h, -1, 30, 30, width, height, 0x40)
                await asyncio.sleep(.85)
                r = w.RECT()
                user.GetClientRect(h, c.byref(r))
                # PrintWindow cannot read the WGPU swapchain. Capture only the
                # foreground client rectangle from the composed desktop.
                origin = w.POINT()
                user.ClientToScreen(h, c.byref(origin))
                assert all(user.WindowFromPoint(w.POINT(origin.x+x,origin.y+y)) == h
                           for x in range(10, r.right, 60) for y in range(10, r.bottom, 60))
                image = ImageGrab.grab((origin.x, origin.y, origin.x+r.right, origin.y+r.bottom))
                assert abs(r.right - width) < 40 and abs(r.bottom - height) < 70
                assert len(image.resize((100, 60)).getcolors(6000)) > 60
                image.save(output / f"window-{width}.png")
                print("PASS resized client", r.right, r.bottom)
            user.SetWindowPos(h, -2, 0, 0, 0, 0, 3)
            user.ShowWindow(h, 6)
            await until("minimized", lambda: user.IsIconic(h))
        manager = await Manager.request_async()
        queue = root / "queue.json"
        previous = queue.stat().st_mtime_ns if queue.exists() else 0
        user.keybd_event(F23, 0, 0, 0)
        user.keybd_event(F23, 0, 2, 0)
        await until("global hotkey playback", lambda: queue.exists() and queue.stat().st_mtime_ns > previous)
        item = await session(manager, "NPDesktopB" if restart else "NPDesktopA")
        playing = lambda: item.get_playback_info().playback_status.name == "PLAYING"
        paused = lambda: item.get_playback_info().playback_status.name == "PAUSED"
        await until("SMTC playing", playing)
        if not restart:
            user.PostMessageW(h, TRAY, 1, 0x202)
            await until("tray left callback restores window", lambda: not user.IsIconic(h))
            assert await item.try_pause_async()
            await until("SMTC pause", paused)
            assert await item.try_play_async()
            await until("SMTC resume", playing)
            assert await item.try_skip_next_async()
            item = await session(manager, "NPDesktopB")
            await asyncio.sleep(2)
            user.PostMessageW(h, TRAY, 1, 0x208)
            await until("tray middle callback pauses", paused)
            await until("queue checkpoint", lambda: json.loads(queue.read_text())["position"] > 1400)
        else:
            await asyncio.sleep(.65)
            assert await item.try_pause_async()
            await until("restored playback paused", paused)
        user.PostMessageW(h, 0x10, 0, 0)
        assert p.wait(timeout=10) == 0
        await until("tray and binding released", lambda: not tray(h) and available())
        snap = json.loads(queue.read_text())
        assert len(snap["tracks"]) == 2 and snap["index"] == 1
        return snap["position"]
    finally:
        if p.poll() is None:
            p.terminate()
            p.wait()


async def main():
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        (root / "client.json").write_text(json.dumps({"volume": 2, "bindings": {"global": {"toggle_play": "F23"}}}))
        for letter in "AB":
            with wave.open(str(root / f"NPDesktop{letter}.wav"), "wb") as f:
                f.setparams((2, 2, 48000, 0, "NONE", ""))
                f.writeframes(bytes(48000 * 4 * 40))
        before = await check(root, False)
        after = await check(root, True)
        assert before + 300 < after < before + 4000, (before, after)
        print(f"PASS restart second track {before} -> {after} ms")


asyncio.run(main())
