#!/usr/bin/env bash
# Builds PageLifter for Windows from a release build (Git Bash):
#   dist/PageLifter-<version>-windows-x86_64.zip
#
#   cargo build --release -p pagelifter-app
#   packaging/windows/build-zip.sh [version]
#
# One folder: PageLifter.exe, the DLLs it finds beside itself, models/.
# Unzip anywhere and run PageLifter.exe.
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd)
cd "$root"
version=${1:-$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)}
version=${version#v}
rel=target/release
dist=dist
dir="$dist/PageLifter"
rm -rf "$dir" && mkdir -p "$dir"
cp "$rel/pagelifter.exe" "$dir/PageLifter.exe"
for dll in "$rel"/*.dll; do
  [ -e "$dll" ] && cp "$dll" "$dir/"
done
git ls-files models | while read -r f; do
  mkdir -p "$dir/$(dirname "$f")"
  cp "$f" "$dir/$f"
done
cp LICENSE THIRD-PARTY.md "$dir/"
zip="PageLifter-$version-windows-x86_64.zip"
rm -f "$dist/$zip"
(cd "$dist" && 7z a -tzip -mx=5 "$zip" PageLifter >/dev/null)
echo "$dist/$zip"
