"""Apply the desktop project's NSIS wizard to a verified native release ZIP."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import tomllib
import zipfile
from hashlib import file_digest


def sha(path):
    with path.open("rb") as stream:
        return file_digest(stream, "sha256").hexdigest()


def main():
    archive = Path(sys.argv[1]).resolve()
    here = Path(__file__).resolve().parent
    project = here.parents[1]
    original = project / "src-tauri"
    version = tomllib.loads((here/"Cargo.toml").read_text("utf8"))["package"]["version"]
    if sha(archive) != Path(str(archive)+".sha256").read_text("ascii").split()[0]:
        raise ValueError("Release archive checksum mismatch")
    config = json.loads((original/"tauri.conf.json").read_text("utf8"))
    windows = config["bundle"]["windows"]
    windows["webviewInstallMode"] = {"type": "skip"}
    for key in ("template", "installerHooks", "installerIcon"):
        windows["nsis"][key] = str((original/windows["nsis"][key]).resolve())
    binary = "NeriPlayerNative"
    product = "NeriPlayer Native"
    cli = project/"node_modules/@tauri-apps/cli/tauri.js"
    seven = Path(os.environ["ProgramFiles"])/"7-Zip/7z.exe"
    with tempfile.TemporaryDirectory(prefix="neri-nsis-") as temp:
        # Isolate the CLI's manifest edits and target folder from the Vue build.
        stage = Path(temp)
        src = stage/"src-tauri"
        release = src/"target/release"
        release.mkdir(parents=True)
        (src/"src").mkdir()
        (src/"src/main.rs").write_text("fn main() {}\n", encoding="utf8")
        (src/"Cargo.toml").write_text(
            f'[package]\nname="{binary}"\nversion="{version}"\nedition="2024"\n', encoding="utf8")
        resources = {}
        with zipfile.ZipFile(archive) as z:
            for name in ["NeriPlayer.exe", "使用说明.txt", "LICENSE", "licenses/AMLL.txt", "licenses/DSP.txt"]:
                path = release/f"{binary}.exe" if name.endswith(".exe") else src/name
                path.parent.mkdir(exist_ok=True)
                path.write_bytes(z.read(f"NeriPlayer/{name}"))
                if path.parent != release:
                    resources[name] = name
        settings = {
            "productName": product, "version": version,
            "identifier": config["identifier"]+".native",
            "bundle": {"active": True, "targets": ["nsis"], "windows": windows,
                       "publisher": "NeriPlayer", "resources": resources,
                       "icon": [windows["nsis"]["installerIcon"]],
                       "category": config["bundle"]["category"],
                       "shortDescription": config["bundle"]["shortDescription"]},
        }
        (src/"tauri.conf.json").write_text(json.dumps(settings), encoding="utf8")
        subprocess.run(["node", cli, "bundle", "--ci", "-b", "nsis"], cwd=src, check=True,
                       env=dict(os.environ, CARGO_TARGET_DIR=str(src/"target"), RUSTUP_TOOLCHAIN="stable"))
        setup, = (release/"bundle/nsis").glob("*-setup.exe")
        unpack = stage/"check"
        subprocess.run([seven, "x", setup, f"-o{unpack}", "-y"], check=True, stdout=subprocess.DEVNULL)
        for name in [f"{binary}.exe", *resources]:
            source = release/name if name.endswith(".exe") else src/name
            if sha(source) != sha(unpack/name):
                raise ValueError(f"Bad installer payload: {name}")
        print("PASS NSIS extraction: native executable and all four documents match")
        out = here/"dist"/setup.name
        if out.exists() or Path(str(out)+".sha256").exists():
            raise FileExistsError(out)
        shutil.copy2(setup, out)
        checksum = f"{sha(out)}  {out.name}\n"
        Path(str(out)+".sha256").write_text(checksum, encoding="utf8")
        print(out, out.stat().st_size, checksum)


if __name__ == "__main__":
    main()
