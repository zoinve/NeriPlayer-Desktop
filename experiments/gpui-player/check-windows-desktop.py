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


async def check_chrome(h, root, origin, width):
    scale = user.GetDpiForWindow(h) / 96
    def at(x, y, screen=False):
        return ((round(y*scale) + (origin.y if screen else 0)) << 16) | (round(x*scale) + (origin.x if screen else 0))
    # GPUI uses the hovered title-bar control when answering WM_NCHITTEST.
    previous = w.POINT()
    user.GetCursorPos(c.byref(previous))
    try:
        for x, role in [(width/scale/2, 2), (width/scale-110, 8), (width/scale-68, 9), (width/scale-26, 20)]:
            assert user.SetCursorPos(origin.x + round(x*scale), origin.y + round(18*scale))
            user.SendMessageW(h, 0x200, 0, at(x, 18))
            await asyncio.sleep(.15)
            hit = user.SendMessageW(h, 0x84, 0, at(x, 18, True))
            assert hit == role, (x, role, hit)
    finally:
        user.SetCursorPos(previous.x, previous.y)
    print("PASS WM_NCHITTEST caption/minimize/maximize/close", flush=True)
    if width/scale < 900:
        return
    def saved():
        return json.loads((root / "client.json").read_text()).get("sidebar_width")
    for start, target, expected in [(228, 380, 340), (340, 155, 188), (188, 268, 268)]:
        # Deliver the synthetic drag in order across SetCapture / ReleaseCapture.
        user.SendMessageW(h, 0x200, 0, at(start, 400))
        await asyncio.sleep(.15)
        user.SendMessageW(h, 0x201, 1, at(start, 400))
        await asyncio.sleep(.1)
        user.SendMessageW(h, 0x200, 1, at(target, 400))
        await asyncio.sleep(.15)
        user.SendMessageW(h, 0x202, 0, at(target, 400))
        await until(f"sidebar drag {start} -> {expected}", lambda: saved() == expected)


async def check_volume(h, root):
    scale = user.GetDpiForWindow(h) / 96
    r = w.RECT()
    user.GetClientRect(h, c.byref(r))
    if r.right / scale <= 1260:
        return
    def at(right):
        return (round(r.bottom - 36 * scale) << 16) | round(r.right - right * scale)
    def volume():
        return json.loads((root / "client.json").read_text())["volume"]
    # Wait for the tray restore and the 320ms volume drawer transition.
    await asyncio.sleep(.5)
    # GPUI rechecks the physical cursor after mouse capture is released.
    origin, previous = w.POINT(), w.POINT()
    user.ClientToScreen(h, c.byref(origin))
    user.GetCursorPos(c.byref(previous))
    x, y = origin.x + r.right, origin.y + r.bottom
    try:
        user.SetWindowPos(h, -1, 0, 0, 0, 0, 3)
        user.SetForegroundWindow(h)
        for msg, buttons, right in [(0x200, 0, 186), (0x200, 0, 290), (0x201, 1, 290),
                                    (0x200, 1, 258), (0x202, 0, 258)]:
            user.SetCursorPos(round(x - right * scale), round(y - 36 * scale))
            user.SendMessageW(h, msg, buttons, at(right))
            await asyncio.sleep(.5 if right == 186 else .08)
        ImageGrab.grab((x-round(450*scale), y-round(76*scale), x, y),
                       all_screens=True).save(output / "volume-drag.png")
        print("drag result", volume(), flush=True)
        await until("mini volume drag to midpoint", lambda: 48 <= volume() <= 52)
        for right, delay in [(186, .45), (258, .08), (328, .1)]:
            user.SetCursorPos(round(x - right * scale), round(y - 36 * scale))
            user.SendMessageW(h, 0x200, 0, at(right))
            await asyncio.sleep(delay)
        for msg, buttons in [(0x201, 1), (0x202, 0)]:
            user.SendMessageW(h, msg, buttons, at(328))
            await asyncio.sleep(.08)
        await asyncio.sleep(.2)
        ImageGrab.grab((x-round(450*scale), y-round(76*scale), x, y),
                       all_screens=True).save(output / "volume-edit.png")
    finally:
        user.SetCursorPos(previous.x, previous.y)
        user.SetWindowPos(h, -2, 0, 0, 0, 0, 3)
    async def enter(text):
        for key in [*map(ord, text), 13]:
            scan = user.MapVirtualKeyW(key, 0) << 16
            user.PostMessageW(h, 0x100, key, scan | 1)
            user.PostMessageW(h, 0x101, key, scan | 0xc0000001)
            await asyncio.sleep(.08)
    midpoint = volume()
    await enter("101")
    assert volume() == midpoint, "out-of-range volume accepted"
    await enter("2")
    await until("mini volume numeric entry restores 2%", lambda: volume() == 2)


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
            scale = user.GetDpiForWindow(h) / 96
            for logical_width, logical_height in [(860, 600), (1410, 865)]:
                width = min(round(logical_width * scale), user.GetSystemMetrics(0) - 60)
                height = min(round(logical_height * scale), user.GetSystemMetrics(1) - round(100 * scale))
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
                assert abs(r.right - width) < 40*scale and abs(r.bottom - height) < 70*scale, (r.right,r.bottom,width,height)
                assert len(image.resize((100, 60)).getcolors(6000)) > 60
                image.save(output / f"window-{width}.png")
                print("PASS resized client", r.right, r.bottom)
                if logical_width == 1410:
                    await check_chrome(h, root, origin, r.right)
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
            await check_volume(h, root)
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
