"""Package a Windows release and verify the extracted application before delivery."""
from datetime import datetime, timezone
from hashlib import file_digest
from pathlib import Path
import ctypes
import os
import re
import subprocess
import sys
import tempfile
import tomllib
import zipfile


def sha(path):
    with path.open("rb") as stream:
        return file_digest(stream, "sha256").hexdigest()


def verify_binary(exe):
    with exe.open("rb") as stream:
        stream.seek(0x3C)
        stream.seek(int.from_bytes(stream.read(4), "little"))
        header = stream.read(96)
    if header[:6] != b"PE\0\0\x64\x86" or header[92:94] != b"\x02\0":
        raise ValueError("Expected Windows x64 GUI release")
    dumpbin = next(Path(os.environ["ProgramFiles"]).glob(
        "Microsoft Visual Studio/*/*/VC/Tools/MSVC/*/bin/Hostx64/x64/dumpbin.exe"))
    deps = subprocess.check_output([dumpbin, "/dependents", exe])
    dlls = sorted(set(d.decode().lower() for d in re.findall(rb"(?im)^\s*([\w.-]+\.dll)\s*$", deps)))
    system = Path(os.environ["SystemRoot"]) / "System32"
    if "user32.dll" not in dlls:
        raise ValueError("Cannot inspect PE imports")
    for dll in dlls:
        if dll.startswith(("vcruntime", "msvcp")) or not (dll.startswith("api-ms-") or (system/dll).is_file()):
            raise ValueError(f"Review runtime dependency: {dll}")
    if not ctypes.windll.shell32.ExtractIconExW(str(exe), -1, None, None, 0):
        raise ValueError("Missing application icon")
    handle = ctypes.c_uint()
    if not ctypes.windll.version.GetFileVersionInfoSizeW(str(exe), ctypes.byref(handle)):
        raise ValueError("Missing version information")
    print(f"PASS x64 GUI, icon, version info, {len(dlls)} system imports", flush=True)
    return dlls


def main():
    if not __debug__:
        raise RuntimeError("Run package tests without Python -O")
    os.chdir(Path(__file__).resolve().parent)
    root = Path(os.environ.get("NERI_WIN_BUILD", Path(tempfile.gettempdir()) / "opencode/np-win"))
    exe = root / "build/release/neri-gpui-probe.exe"
    dlls = verify_binary(exe)
    version = tomllib.loads(Path("Cargo.toml").read_text(encoding="utf8"))["package"]["version"]
    stamp = datetime.now(timezone.utc).strftime("%Y%m%d%H%M%S")
    name = f"NeriPlayer-Native-{version}-win-x64-{stamp}"
    evidence = root / name
    evidence.mkdir()
    (evidence / "imports.txt").write_text("\n".join(dlls), encoding="ascii")
    dist = Path("dist")
    dist.mkdir(exist_ok=True)
    final = dist / f"{name}.zip"
    files = {
        "NeriPlayer.exe": exe,
        "使用说明.txt": Path("windows-readme.txt"),
        "LICENSE": Path("../../LICENSE"),
        "licenses/AMLL.txt": Path("../../vendor/applemusic-like-lyrics/LICENSE"),
        "licenses/DSP.txt": Path("../../src-tauri/crates/neri-playback/native/dsp/LICENSE"),
    }
    with tempfile.TemporaryDirectory(dir=dist) as stage, tempfile.TemporaryDirectory(prefix="Neri 原生 ") as folder:
        candidate = Path(stage) / final.name
        with zipfile.ZipFile(candidate, "x", zipfile.ZIP_DEFLATED, compresslevel=7) as archive:
            for relative, source in files.items():
                archive.write(source, f"NeriPlayer/{relative}")
        digest = sha(candidate)
        with zipfile.ZipFile(candidate) as archive:
            if archive.testzip() is not None:
                raise ValueError("ZIP CRC failed")
            archive.extractall(folder)
        extracted = Path(folder) / "NeriPlayer"
        for relative, source in files.items():
            if sha(extracted / relative) != sha(source):
                raise ValueError(relative)
        print("PASS ZIP CRC and extracted SHA256", flush=True)
        with (evidence / "result.txt").open("w", encoding="utf8") as log:
            subprocess.run([sys.executable, "-X", "utf8", "check-windows-desktop.py",
                            extracted / "NeriPlayer.exe", evidence],
                           stdout=log, stderr=subprocess.STDOUT, check=True, timeout=150)
        print((evidence / "result.txt").read_text(encoding="utf8"))
        candidate.rename(final)
        checksum = f"{digest}  {final.name}\n"
        final.with_suffix(".zip.sha256").write_text(checksum, encoding="ascii")
        print(final.resolve(), final.stat().st_size, digest)
        print("Evidence:", evidence)


if __name__ == "__main__":
    main()
