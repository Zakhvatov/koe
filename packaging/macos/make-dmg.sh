#!/usr/bin/env bash
set -euo pipefail
version=${1:?version}
arch=${2:?arch}
bin=${3:?binary directory}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
app="$work/stage/Koe.app"
icons="$work/AppIcon.iconset"
mkdir -p "$icons" "$app/Contents/"{MacOS,Resources} release
for size in 16 32 128 256 512; do
  for scale in 1 2; do
    suffix=""
    if [[ $scale == 2 ]]; then suffix="@2x"; fi
    pixels=$((size * scale))
    sips -z "$pixels" "$pixels" docs/assets/logo.png --out "$icons/icon_${size}x${size}${suffix}.png" >/dev/null
  done
done
iconutil -c icns "$icons" -o "$app/Contents/Resources/AppIcon.icns"
cp "$bin/koe" "$bin/koe-ctl" "$app/Contents/MacOS/"
cp LICENSE crates/koe-app/assets/fonts/*OFL.txt "$app/Contents/Resources/"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleIdentifier</key><string>dev.koe.app</string>
  <key>CFBundleName</key><string>Koe</string>
  <key>CFBundleExecutable</key><string>koe</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleIconFile</key><string>AppIcon.icns</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSUIElement</key><true/>
  <key>NSPrincipalClass</key><string>NSApplication</string>
  <key>NSMicrophoneUsageDescription</key><string>Koe записывает диктовку для локального распознавания речи.</string>
</dict></plist>
PLIST
plutil -lint "$app/Contents/Info.plist"
codesign --force --sign - "$app/Contents/MacOS/koe-ctl"
codesign --force --deep --sign - "$app"
codesign --verify --deep --strict "$app"
ln -s /Applications "$work/stage/Applications"
image="release/Koe-$version-macos-$arch.dmg"
hdiutil create -volname Koe -srcfolder "$work/stage" -format UDZO "$image"
hdiutil verify "$image"
