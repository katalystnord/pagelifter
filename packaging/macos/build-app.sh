#!/usr/bin/env bash
# Builds PageLifter for macOS from a release build:
#   dist/PageLifter-<version>-macos-<arch>.dmg   (PageLifter.app inside)
#
#   cargo build --release -p pagelifter-app
#   packaging/macos/build-app.sh [version]
#
# The app holds the program, the native libraries it finds beside itself
# (rpath @executable_path) and models/, all in Contents/MacOS. It is not
# signed: the first time, open System Settings → Privacy & Security and click Open Anyway
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd)
cd "$root"
version=${1:-$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)}
version=${version#v}
arch=$(uname -m)
rel=target/release
dist=dist
app="$dist/PageLifter.app"
rm -rf "$app" && mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
install -m 755 "$rel/pagelifter" "$app/Contents/MacOS/"
for lib in "$rel"/*.dylib; do
  [ -e "$lib" ] && install -m 644 "$lib" "$app/Contents/MacOS/"
done
git ls-files models | while read -r f; do
  mkdir -p "$app/Contents/MacOS/$(dirname "$f")"
  install -m 644 "$f" "$app/Contents/MacOS/$f"
done
install -m 644 LICENSE THIRD-PARTY.md "$app/Contents/Resources/"

# The icon, from the SVG (needs rsvg-convert; iconutil is macOS's own).
if command -v rsvg-convert >/dev/null; then
  set_dir="$dist/pagelifter.iconset"
  rm -rf "$set_dir" && mkdir -p "$set_dir"
  for s in 16 32 128 256 512; do
    rsvg-convert -w $s -h $s packaging/linux/pagelifter.svg -o "$set_dir/icon_${s}x${s}.png"
    rsvg-convert -w $((s * 2)) -h $((s * 2)) packaging/linux/pagelifter.svg -o "$set_dir/icon_${s}x${s}@2x.png"
  done
  iconutil -c icns "$set_dir" -o "$app/Contents/Resources/pagelifter.icns"
fi

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>PageLifter</string>
  <key>CFBundleDisplayName</key><string>PageLifter</string>
  <key>CFBundleIdentifier</key><string>com.katalystnord.pagelifter</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleExecutable</key><string>pagelifter</string>
  <key>CFBundleIconFile</key><string>pagelifter</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSCameraUsageDescription</key><string>PageLifter photographs the book under your camera.</string>
  <key>NSMicrophoneUsageDescription</key><string>PageLifter listens for the word "scan" when Voice is on. Nothing is recorded.</string>
</dict>
</plist>
PLIST

dmg="$dist/PageLifter-$version-macos-$arch.dmg"
rm -f "$dmg"
hdiutil create -volname PageLifter -srcfolder "$app" -ov -format UDZO "$dmg"
echo "$dmg"
