#!/bin/bash
set -eu
cd "$(dirname "$0")"
export PATH="$HOME/.cargo/bin:$PATH"
link_args=()
if test -x "$HOME/neri-arch-tools/usr/bin/aarch64-linux-gnu-g++-14"; then
  export PATH="$HOME/neri-arch-tools/usr/bin:$PATH"
  link_args+=(-L "native=$HOME/neri-arch-tools/usr/lib/gcc-cross/aarch64-linux-gnu/14")
fi
export CARGO_TARGET_DIR="$HOME/neri-gpui-target"
export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=aarch64-linux-gnu-gcc
export CC_aarch64_unknown_linux_gnu=aarch64-linux-gnu-gcc CXX_aarch64_unknown_linux_gnu=aarch64-linux-gnu-g++-14 AR_aarch64_unknown_linux_gnu=aarch64-linux-gnu-ar
export PKG_CONFIG_ALLOW_CROSS=1 PKG_CONFIG_LIBDIR_aarch64_unknown_linux_gnu=/usr/lib/aarch64-linux-gnu/pkgconfig:/usr/share/pkgconfig
export CXXFLAGS_aarch64_unknown_linux_gnu="-B/usr/aarch64-linux-gnu/bin/ -isystem /usr/lib/gcc-cross/aarch64-linux-gnu/14/include"
# GPUI 0.3 uses std::mem::DropGuard, still unstable on Rust 1.95.
if rustc -V | grep -q 'rustc 1.95\.'; then
  export RUSTC_WRAPPER="$PWD/gpui-rustc.sh"
fi
renderer="$CARGO_TARGET_DIR/neri-renderer"
export NERI_ASSETS="$CARGO_TARGET_DIR/neri-assets"
if ! test -f "$NERI_ASSETS/.ready" || test prepare-fonts.py -nt "$NERI_ASSETS/.ready"; then
  python3 prepare-fonts.py "$NERI_ASSETS"
  touch "$NERI_ASSETS/.ready"
fi
python3 prepare-renderer.py "$renderer"
window="$CARGO_TARGET_DIR/neri-window"
python3 prepare-window.py "$window"
target=aarch64-unknown-linux-gnu
if [[ ${1:-} == --x64 ]]; then
  target=x86_64-unknown-linux-gnu
  link_args=()
fi
cargo --config "patch.crates-io.gpui.path='$window'" --config "patch.crates-io.gpui_renderer_wgpu.path='$renderer'" rustc --release --target "$target" -j "${NERI_JOBS:-10}" -- "${link_args[@]}"
