"""Build native Win32 GPUI with the same WGPU scene passes as the Linux client."""
from pathlib import Path
import os
import shutil
import subprocess
import sys
import tempfile

os.chdir(Path(__file__).resolve().parent)
os.environ["PYTHONUTF8"] = "1"
root = Path(os.environ.get("NERI_WIN_BUILD", Path(tempfile.gettempdir())/"opencode/np-win"))
root.mkdir(parents=True, exist_ok=True)
os.environ["CARGO_TARGET_DIR"] = str(root/"build")
os.environ.setdefault("CARGO_PROFILE_DEV_DEBUG", "0")

def newest(folder, pattern):
    return max((p for p in folder.glob(pattern) if p.is_dir()),
               key=lambda p: tuple(map(int, p.name.split("."))))

if not os.environ.get("VCToolsInstallDir") or not os.environ.get("WindowsSdkDir"):
    vs = next(Path(os.environ["ProgramFiles"]).glob("Microsoft Visual Studio/*/*/VC/Tools/MSVC"))
    vc = newest(vs, "14.*")
    sdk = Path(os.environ["ProgramFiles(x86)"])/"Windows Kits/10"
    version = newest(sdk/"Lib", "10.*").name
    cmake = vs.parents[2]/"Common7/IDE/CommonExtensions/Microsoft/CMake"
    os.environ.update(
        PATH=os.pathsep.join(map(str, [vc/"bin/Hostx64/x64", sdk/"bin"/version/"x64",
                                       cmake/"CMake/bin", cmake/"Ninja", os.environ["PATH"]])),
        LIB=os.pathsep.join(map(str, [vc/"lib/x64",sdk/"Lib"/version/"ucrt/x64",sdk/"Lib"/version/"um/x64"])),
        INCLUDE=os.pathsep.join(map(str, [vc/"include", *[sdk/"Include"/version/k for k in ("ucrt","shared","um","winrt")]])),
        VCToolsInstallDir=str(vc)+"\\", WindowsSdkDir=str(sdk)+"\\", WindowsSDKVersion=version+"\\",
        CMAKE_GENERATOR="Ninja",
    )

if fxc := shutil.which("fxc.exe"):
    os.environ.setdefault("GPUI_FXC_PATH", fxc)
assets = Path(os.environ.setdefault("NERI_ASSETS", str(root/"assets")))
if not (assets/"Chrome.ttf").exists() or Path("prepare-fonts.py").stat().st_mtime > (assets/"Chrome.ttf").stat().st_mtime:
    subprocess.run([sys.executable, "prepare-fonts.py", assets], check=True)
registry = Path.home()/".cargo/registry/src"
if not all(any(registry.glob(f"*/{k}-0.3.0")) for k in ("gpui", "gpui_platform_windows", "gpui_renderer_wgpu")):
    subprocess.run(["cargo","+stable","fetch","--target","x86_64-pc-windows-msvc"], check=True)
for name in ("window","renderer"):
    subprocess.run([sys.executable, f"prepare-{name}.py", root/name], check=True)
os.environ["RUSTC_BOOTSTRAP"]="gpui"
lib=root/"window/src/gpui.rs"
lib.write_text("#![feature(drop_guard)]\n"+lib.read_text().replace("#![feature(drop_guard)]\n",""))
context = root/"renderer/src/wgpu_context.rs"
anchor = "wgpu::Backends::VULKAN | wgpu::Backends::GL"
assert context.read_text().count(anchor)==1
context.write_text(context.read_text().replace(anchor,"wgpu::Backends::DX12 | wgpu::Backends::VULKAN"))
platform = root/"platform"
shutil.copytree(next(registry.glob("*/gpui_platform_windows-0.3.0")),platform,dirs_exist_ok=True)
with (platform/"Cargo.toml").open("a") as manifest:
    manifest.write('\n[dependencies.gpui_renderer_wgpu]\nversion = "=0.3.0"\n')
shutil.copyfile("windows-graphics.rs",platform/"src/graphics.rs")
args = ["cargo","+stable"]
macros=root/"macros"
shutil.copytree(next(registry.glob("*/gpui-macros-0.3.0")),macros,dirs_exist_ok=True)
derive=macros/"src/derive_inspector_reflection.rs"
derive.write_text(derive.read_text().replace("line.trim_prefix(' ')", "line.strip_prefix(' ').unwrap_or(&line)"))
args.extend(["--config",f"patch.crates-io.gpui-macros.path='{macros.as_posix()}'"])
for package, path in [("gpui","window"),("gpui_renderer_wgpu","renderer"),("gpui_platform_windows","platform")]:
    args.extend(["--config",f"patch.crates-io.{package}.path='{(root/path).as_posix()}'"])
command = "build"
if sys.argv[1:2] == ["--test-native"]:
    command = "test"
    del sys.argv[1]
sys.exit(subprocess.call([*args,command,"-j",os.environ.get("NERI_JOBS","10"),*sys.argv[1:]]))
