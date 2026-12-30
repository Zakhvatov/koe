#!/usr/bin/env bash
set -euo pipefail
version=${1:?version}
bin=${2:-target/release}
root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
chmod 755 "$root"
export LC_ALL=C
mkdir -p "$root/DEBIAN" "$root/usr/share/applications" release
for tool in koe koe-ctl; do
  readelf -h "$bin/$tool" | grep 'Machine:.*X86-64'
  install -Dm755 "$bin/$tool" "$root/usr/local/bin/$tool"
done
glibc=$(objdump -T "$bin/koe" "$bin/koe-ctl" | grep -oE 'GLIBC_[0-9.]+' | sort -Vu | tail -1)
glibc=${glibc#GLIBC_}
install -Dm644 docs/assets/logo.png "$root/usr/share/icons/hicolor/512x512/apps/koe.png"
install -d "$root/usr/share/doc/koe"
cp LICENSE crates/koe-app/assets/fonts/*OFL.txt "$root/usr/share/doc/koe/"
cat > "$root/usr/share/applications/koe.desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=Koe
Exec=/usr/local/bin/koe
Icon=koe
Categories=AudioVideo;Audio;Accessibility;
Terminal=false
DESKTOP
cat > "$root/DEBIAN/control" <<CONTROL
Package: koe
Version: $version
Architecture: amd64
Maintainer: Koe contributors <d0kur0@users.noreply.github.com>
Section: sound
Priority: optional
Depends: libc6 (>= $glibc), libgcc-s1, libasound2t64 | libasound2, libgtk-3-0t64 | libgtk-3-0, libayatana-appindicator3-1, libxdo3, libxkbcommon-x11-0, libfontconfig1, libxtst6
Recommends: ffmpeg, wtype
Description: Offline voice typing with TinyASR
 CPU speech recognition for Russian, English and Ukrainian with koe-ctl.
CONTROL
deb="release/Koe-$version-linux-x64.deb"
dpkg-deb --root-owner-group --build "$root" "$deb"
dpkg-deb --info "$deb"
dpkg-deb --contents "$deb" | tee "$root/files"
for tool in koe koe-ctl; do grep -F "./usr/local/bin/$tool" "$root/files" | grep "/$tool$"; done
