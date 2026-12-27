#!/bin/bash
# Package the exact executable already tested on the target.
set -euo pipefail
cd "$(dirname "$0")"
export LC_ALL=C
bin=${1:?usage: bash package-arm.sh TESTED_BINARY}
readelf -h "$bin" | grep -q 'Machine:.*AArch64'
version="0.1.0~test$(date -u +%Y%m%d%H%M%S)"
name=neriplayer-native-test
app=io.neriplayer.Native
out="${name}_${version}_arm64.deb"
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
doc="$stage/usr/share/doc/$name"
install -Dm755 "$bin" "$stage/usr/bin/$name"
install -Dm644 ../../src-tauri/icons/128x128@2x.png "$stage/usr/share/icons/hicolor/256x256/apps/$app.png"
install -Dm644 ../../LICENSE "$doc/copyright"
install -m644 README.md MIGRATION.md "$doc/"
install -m644 ../../vendor/applemusic-like-lyrics/LICENSE "$doc/LICENSE-amll"
install -m644 ../../src-tauri/crates/neri-playback/native/dsp/LICENSE "$doc/LICENSE-dsp"
install -d "$stage/DEBIAN" "$stage/usr/share/applications" dist
chmod 755 "$stage"
cat > "$stage/usr/share/applications/$app.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=NeriPlayer Native (Test)
Name[zh_CN]=NeriPlayer 原生测试版
Exec=/usr/bin/$name --library
Icon=$app
Terminal=false
Categories=AudioVideo;Audio;Player;
EOF
cat > "$stage/DEBIAN/control" <<EOF
Package: $name
Version: $version
Architecture: arm64
Section: sound
Priority: optional
Maintainer: NeriPlayer Local Test <test@localhost.invalid>
Installed-Size: $(du -sk "$stage/usr" | cut -f1)
Depends: libc6 (>= 2.39), libgcc-s1, libstdc++6, libssl3t64, libasound2t64, libdbus-1-3, libxkbcommon0, libwayland-client0, libvulkan1, libfontconfig1, ca-certificates, python3, python3-gi, gir1.2-gtk-3.0, gir1.2-webkit2-4.1
Recommends: xdg-desktop-portal, libsecret-1-0
Description: NeriPlayer native GPUI and Rust backend integration test
 For ARM64 Linux desktops with Wayland and Vulkan.
EOF
dpkg-deb --root-owner-group -Zzstd --build "$stage" "dist/$out"
cd dist
sha256sum "$out" | tee "$out.sha256"
