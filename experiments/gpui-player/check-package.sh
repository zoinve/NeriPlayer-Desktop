#!/bin/bash
# Run in a private GNOME Wayland fixture directory on the test machine.
set -euo pipefail
deb=${1:?expected the .deb filename}
sha256sum -c "$deb.sha256"
test "$(dpkg-deb -f "$deb" Architecture)" = "$(dpkg --print-architecture)"
work=$(mktemp -d "$PWD/run.XXXXXXXX")
cp A.flac B.flac B.png signal.wav measure.py "$work/"
dpkg-deb -x "$deb" "$work/root"
cd "$work"
entry=root/usr/share/applications/io.neriplayer.Native.desktop
desktop-file-validate "$entry"
grep -qx 'Exec=/usr/bin/neriplayer-native-test --library' "$entry"
ln -s root/usr/bin/neriplayer-native-test probe
sha256sum probe
ldd ./probe > libraries.txt
if grep 'not found' libraries.txt; then exit 1; fi
export XDG_DATA_HOME="$work/data" XDG_CONFIG_HOME="$work/config" XDG_CACHE_HOME="$work/cache"
export XDG_DATA_DIRS="$work/root/usr/share:/usr/local/share:/usr/share"
mkdir -p "$XDG_DATA_HOME" "$XDG_CONFIG_HOME" "$XDG_CACHE_HOME"
echo "PASS desktop entry and linked libraries in $work"
python3 measure.py --media
for mode in play download; do
    NERI_MOD_CAPTURE=1 NERI_MOD_VIEW=$mode python3 measure.py --client | tee "$mode.log"
    cp client.png "$mode.png"
    echo "$mode: $(grep -c '^PASS' "$mode.log") PASS"
done
