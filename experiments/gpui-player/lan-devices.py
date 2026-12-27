"""Run the GPUI LAN smoke test across two SSH hosts with private test directories."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import re
import shlex
import subprocess
import sys

RUN = r"""
set -eu
cd "$1"
role=$2
export XDG_RUNTIME_DIR=/run/user/$(id -u)
export DBUS_SESSION_BUS_ADDRESS=unix:path=$XDG_RUNTIME_DIR/bus
export WAYLAND_DISPLAY=wayland-0
export NERI_LAN_ROLE=$role
if [ "$3" = large ]; then export NERI_LAN_LARGE=1; fi
systemd-inhibit --list | grep GPUI-test | grep block
echo "device $(uname -m) $(sha256sum /proc/sys/kernel/random/boot_id | cut -c1-12)"
base=$PWD
export XDG_CONFIG_HOME=$(mktemp -d "$base"/run.XXXXXXXX)
cd "$XDG_CONFIG_HOME"
set --
if [ "$role" = host ]; then
    set -- "$base/A.flac" "$base/B.flac"
    stat -c 'fixture %s' "$@"
elif [ -x "$base/stage/usr/bin/weston" ]; then
    lib=$base/stage/usr/lib/x86_64-linux-gnu
    export WAYLAND_DISPLAY=np-guest-$$
    # GPUI requires wl_seat, which Weston's bare headless backend lacks.
    Xvfb -displayfd 3 -screen 0 1280x960x24 -nolisten tcp 3>display >xvfb.log 2>&1 &
    xvfb=$!
    trap 'kill "$xvfb" 2>/dev/null || true' EXIT
    for i in {1..100}; do
        [ ! -s display ] || break
        kill -0 "$xvfb" || { tail xvfb.log; exit 1; }
        sleep .03
    done
    export DISPLAY=:$(cat display)
    LD_LIBRARY_PATH=$lib:$lib/weston \
    WESTON_MODULE_MAP="x11-backend.so=$lib/libweston-14/x11-backend.so;kiosk-shell.so=$lib/weston/kiosk-shell.so" \
    "$base/stage/usr/bin/weston" -B x11 -S "$WAYLAND_DISPLAY" --no-config --shell=kiosk-shell.so \
        --width=1024 --height=768 --renderer=pixman >weston.log 2>&1 &
    pid=$!
    trap 'kill "$pid" "$xvfb" 2>/dev/null || true' EXIT
    for i in {1..100}; do
        [ ! -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY" ] || break
        kill -0 "$pid" || { tail weston.log; exit 1; }
        sleep .03
    done
    export VK_DRIVER_FILES=/usr/share/vulkan/icd.d/lvp_icd.json
fi
test -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY"
timeout 48 "$base/probe" --check-client "$@"
test -s "lan-$role.png"
echo "capture $PWD/lan-$role.png"
"""


def run(options, role):
    host, directory = getattr(options, role)
    ssh = ["ssh", "-o", "BatchMode=yes", "-o", "ConnectTimeout=6"]
    if role == "host":
        for option in options.host_option:
            ssh.extend(["-o", option])
    ssh.append(host)
    size = "large" if options.large else "small"
    result = subprocess.run(ssh + [shlex.join(["bash", "-s", "--", directory, role, size])],
                            input=RUN.encode(), stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                            timeout=65)
    text = result.stdout.decode(errors="replace")
    (options.out / f"{role}.log").write_text(text, encoding="utf-8")
    print(role, text[-6000:], flush=True)
    result.check_returncode()
    path = re.search(r"^capture (.+)$", text, re.M)[1]
    with (options.out / f"lan-{role}.png").open("wb") as image:
        subprocess.run(ssh + [shlex.join(["cat", "--", path])], stdout=image, check=True, timeout=20)
    return text


def verify(host, guest, large):
    logs = (host, guest)
    assert len({re.search(r"^device \S+ (\w+)", t, re.M)[1] for t in logs}) == 2
    assert "mDNS discovered room" in guest and "created protocol v9" in host
    assert "denied guest resume" in guest and "denied guest queue removal" in guest
    assert "host edited while guest offline" in host and "guest reconnected and restored" in guest
    files = re.findall(r"^fixture (\d+)", host, re.M)
    assert len(files) == 2 and all(f"verified {size} bytes SHA-256" in guest for size in files)
    snapshots = [re.findall(r"queue rev=(\d+) current=(\d+) digest=([a-f0-9]{64})", t) for t in logs]
    assert snapshots[0] == snapshots[1] and [(int(r), int(i)) for r, i, _ in snapshots[0]] == [
        (1, 0), (2, 1), (4, 0), (5, 1), (6, 0)]
    print("PASS identical host and guest queue SHA-256", *snapshots[0], sep="\n")
    for text in logs:
        assert "LAN error" not in text and "Audio error" not in text
        assert "step and select opened both decoders" in text and "left and restored" in text
        if large:
            sizes = re.findall(r"receiving chunked snapshot (\d+) bytes", text)
            assert len(sizes) >= 5 and min(map(int, sizes)) > 65536
    samples = [dict(re.findall(r"LAN sample rev=(\d+) elapsed=[\d.]+ position=\d+ error=([-\d.]+)", t))
               for t in logs]
    assert samples[0].keys() == samples[1].keys() and len(samples[0]) >= 3, samples
    for rev in samples[0]:
        a, b = (float(s[rev]) for s in samples)
        print(f"PLAY rev={rev} host={a:+.1f} guest={b:+.1f} delta={abs(a-b):.1f} ms")
        assert abs(a-b) < 150
    a, b = (int(re.search(r"paused at (\d+) ms", t)[1]) for t in logs)
    print(f"PAUSE host={a} guest={b} delta={abs(a-b)} ms")
    assert abs(a-b) < 150
    print("PASS cross-device discovery, media, controls, reconnect, queue and decoder clocks")


if __name__ == "__main__":
    if not __debug__:
        sys.exit("Run without -O: assertions are required")
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("host", "guest"):
        parser.add_argument("--"+key, nargs=2, metavar=("SSH", "DIR"), required=True)
    parser.add_argument("--host-option", action="append", default=[])
    parser.add_argument("--large", action="store_true")
    parser.add_argument("--out", required=True, type=Path)
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=False)
    with ThreadPoolExecutor(2) as pool:
        host, guest = pool.map(lambda role: run(args, role), ("host", "guest"))
    verify(host, guest, args.large)
