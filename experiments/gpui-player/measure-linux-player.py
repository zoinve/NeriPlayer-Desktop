"""Run on the MateBook in a private directory with probe and Benchmark.{wav,lrc,png}."""
import json
import os
from pathlib import Path
import re
import statistics
import subprocess
import tempfile
import time

runtime = Path("/run/user") / str(os.getuid())
socket = next(p for p in runtime.glob("wayland-*") if p.is_socket())
clock = os.sysconf("SC_CLK_TCK")


def sample(pid):
    proc = Path("/proc") / str(pid)
    ticks = sum(map(int, (proc / "stat").read_text().rsplit(")", 1)[1].split()[11:13]))
    mem = {k: int(v) for k, v in re.findall(r"^(\w+):\s+(\d+) kB", (proc / "smaps_rollup").read_text(), re.M)}
    clients = {}
    for fd in (proc / "fdinfo").iterdir():
        try:
            text = fd.read_text(errors="replace")
        except FileNotFoundError:
            continue
        if "drm-engine-gpu:" not in text:
            continue
        drm = dict(re.findall(r"^drm-([\w-]+):\s+(.+)$", text, re.M))
        clients[drm["client-id"]] = drm
    assert clients, "No DRM per-client GPU accounting"
    def total(key):
        return sum(int(c[key].split()[0]) for c in clients.values())
    def mib(value):
        n, unit = value.split()
        return int(n) * {"KiB": 1/1024, "MiB": 1, "B": 1/1048576, "bytes": 1/1048576}[unit]
    return dict(t=time.monotonic(), cpu=ticks/clock, gpu=total("engine-gpu")/1e9,
                cycles=total("cycles-gpu"), rss=mem["Rss"]/1024, pss=mem["Pss"]/1024,
                private=(mem["Private_Clean"]+mem["Private_Dirty"])/1024,
                drm=sum(mib(c["resident-memory"]) for c in clients.values() if "resident-memory" in c))


def measure(pid, seconds):
    rows = [sample(pid)]
    for i in range(1, seconds+1):
        time.sleep(max(0, rows[0]["t"]+i-time.monotonic()))
        rows.append(sample(pid))
    dt = rows[-1]["t"]-rows[0]["t"]
    avg = {k: statistics.mean(row[k] for row in rows) for k in ("rss","pss","private","drm")}
    for k in ("cpu","gpu","cycles"):
        avg[k] = (rows[-1][k]-rows[0][k])/dt
    avg["busy_MHz"] = avg["cycles"]/1e6/avg["gpu"] if avg["gpu"] else 0
    avg["Mcycles_s"] = avg.pop("cycles")/1e6
    avg["gpu"] *= 100
    avg["cpu"] *= 100
    print({k: round(v, 3) for k, v in avg.items()}, flush=True)
    return dict(avg=avg, samples=rows)


def run(label):
    full = label.startswith("full")
    with tempfile.TemporaryDirectory(dir=Path.cwd()) as root:
        env = dict(os.environ, XDG_CONFIG_HOME=root, XDG_DATA_HOME=root, XDG_CACHE_HOME=root,
                   XDG_RUNTIME_DIR=str(runtime), WAYLAND_DISPLAY=socket.name,
                   DBUS_SESSION_BUS_ADDRESS=f"unix:path={runtime}/bus", NERI_PROFILE_PLAYER="1")
        cfg = Path(root)/"NeriPlayer-native"
        cfg.mkdir()
        (cfg/"client.json").write_text(json.dumps({"volume":15, "system":{"auto_update":False}}))
        p = subprocess.Popen(["./probe", "--library" if full else "--play", "Benchmark.wav"],
                             env=env, stdout=subprocess.PIPE, text=True)
        def marker(key):
            for line in p.stdout:
                if line.startswith(("GPU ", "PROFILE ")):
                    print(label, line.strip(), flush=True)
                if line.startswith("PROFILE "+key):
                    return line.strip()
            raise RuntimeError(f"{label} exited before {key}")
        try:
            start = marker("start")
            assert "cover=true" in start and "lyrics=60 " in start
            play = measure(p.pid, 20)
            pause = marker("pause")
            time.sleep(2)
            idle = measure(p.pid, 10)
            result = dict(start=start, pause=pause, play=play, idle=idle)
            Path(label+".json").write_text(json.dumps(result, indent=2))
            return result
        finally:
            p.terminate()
            p.wait(timeout=5)


if __name__ == "__main__":
    runs = [run(label) for label in ("demo1", "full1", "full2", "demo2")]
    assert len({r["start"].split(" pcm=")[0] for r in runs}) == 1
    for name, pair in [("demo", runs[::3]), ("full", runs[1:3])]:
        for phase in ("play","idle"):
            print(name, phase, {k:round(statistics.mean(r[phase]["avg"][k] for r in pair), 2)
                                for k in pair[0][phase]["avg"]})
