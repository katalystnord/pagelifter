#!/usr/bin/env bash
# Builds PageLifter's Linux packages from a release build:
#   dist/pagelifter_<version>_amd64.deb
#   dist/PageLifter-<version>-x86_64.AppImage   (needs appimagetool on PATH)
#
#   cargo build --release -p pagelifter-app
#   packaging/linux/build-packages.sh [version]
#
# Layout (both packages): /usr/lib/pagelifter holds the program, the native
# libraries it finds beside itself (rpath $ORIGIN) and models/. LaMa is not
# included: PageLifter downloads it on demand.
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd)
cd "$root"
version=${1:-$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)}
version=${version#v}
rel=target/release
dist=dist
rm -rf "$dist/stage" && mkdir -p "$dist"

# The program directory, shared by both packages.
lib="$dist/stage/usr/lib/pagelifter"
mkdir -p "$lib"
install -m 755 "$rel/pagelifter" "$lib/"
for so in libonnxruntime.so libsherpa-onnx-c-api.so libsherpa-onnx-cxx-api.so libwebgpu_dawn.so; do
  if [ -e "$rel/$so" ]; then install -m 644 "$rel/$so" "$lib/"; fi
done
# The models as committed (not a locally downloaded LaMa).
git ls-files models | while read -r f; do
  install -D -m 644 "$f" "$lib/$f"
done
install -m 644 LICENSE THIRD-PARTY.md "$lib/"
mkdir -p "$dist/stage/usr/bin"
ln -sf ../lib/pagelifter/pagelifter "$dist/stage/usr/bin/pagelifter"
install -D -m 644 packaging/linux/pagelifter.desktop "$dist/stage/usr/share/applications/pagelifter.desktop"
install -D -m 644 packaging/linux/pagelifter.svg "$dist/stage/usr/share/icons/hicolor/scalable/apps/pagelifter.svg"

# .deb: also the udev rule (USB access for document cameras with a still
# mode and their scan button, for the logged-in user).
deb="$dist/deb"
rm -rf "$deb" && cp -a "$dist/stage" "$deb"
install -D -m 644 packaging/udev/70-pagelifter-scanmax.rules "$deb/usr/lib/udev/rules.d/70-pagelifter-scanmax.rules"
install -D -m 644 LICENSE "$deb/usr/share/doc/pagelifter/copyright"
mkdir -p "$deb/DEBIAN"
size=$(du -sk "$deb/usr" | cut -f1)
cat > "$deb/DEBIAN/control" <<CONTROL
Package: pagelifter
Version: $version
Section: graphics
Priority: optional
Architecture: amd64
Depends: libc6 (>= 2.35), libstdc++6, libasound2 | libasound2t64, libusb-1.0-0, libudev1
Installed-Size: $size
Maintainer: Katalyst Nord <https://github.com/katalystnord>
Homepage: https://github.com/katalystnord/pagelifter
Description: Photos of a book into flat, clean, searchable pages
 PageLifter takes photos of an open book from any camera looking down at
 it, finds the pages, flattens their curve, paints out the fingers holding
 them, reads the text and writes one searchable PDF. Everything runs on
 your own computer.
CONTROL
cat > "$deb/DEBIAN/postinst" <<'POST'
#!/bin/sh
set -e
if command -v udevadm >/dev/null 2>&1; then
  udevadm control --reload-rules || true
  udevadm trigger --subsystem-match=usb --subsystem-match=input || true
fi
POST
chmod 755 "$deb/DEBIAN/postinst"
dpkg-deb --root-owner-group --build "$deb" "$dist/pagelifter_${version}_amd64.deb"

# AppImage.
app="$dist/PageLifter.AppDir"
rm -rf "$app" && cp -a "$dist/stage" "$app"
cp packaging/linux/pagelifter.desktop "$app/"
cp packaging/linux/pagelifter.svg "$app/pagelifter.svg"
cat > "$app/AppRun" <<'RUN'
#!/bin/sh
here=$(dirname "$(readlink -f "$0")")
exec "$here/usr/lib/pagelifter/pagelifter" "$@"
RUN
chmod 755 "$app/AppRun"
if command -v appimagetool >/dev/null 2>&1; then
  ARCH=x86_64 appimagetool --no-appstream "$app" "$dist/PageLifter-${version}-x86_64.AppImage"
else
  echo "appimagetool not found: AppDir left in $app"
fi
rm -rf "$dist/stage" "$deb"
ls -la "$dist"
