#!/usr/bin/env bash
# Smoke test of a packaged PageLifter: unpacks the package from dist/, hides
# the source tree's models (the program would fall back to them) and makes
# the pages of a synthetic photo with the packaged program itself, AI
# flattening and text reading on, so its libraries and models must all load.
#
#   packaging/smoke-test.sh linux|macos|windows
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
platform=$1
# It moves models/ aside while it runs: on a throwaway CI machine only,
# unless asked for with SMOKE_LOCAL=1.
[ -n "${CI:-}${SMOKE_LOCAL:-}" ] || { echo "$0: moves models/ aside; set SMOKE_LOCAL=1 to run it here" >&2; exit 2; }
work=$(mktemp -d)
cargo run --release --locked -q -p pagelifter-capture --example synthetic -- "$work/synthetic.jpg"

case "$platform" in
  linux)
    (cd "$work" && "$root"/dist/*.AppImage --appimage-extract >/dev/null)
    exe="$work/squashfs-root/AppRun" ;;
  macos)
    hdiutil attach -nobrowse -mountpoint "$work/dmg" dist/*.dmg >/dev/null
    exe="$work/dmg/PageLifter.app/Contents/MacOS/pagelifter" ;;
  windows)
    (cd "$work" && 7z x "$root"/dist/*.zip >/dev/null)
    exe="$work/PageLifter/PageLifter.exe" ;;
  *) echo "usage: $0 linux|macos|windows" >&2; exit 2 ;;
esac

mv models models.hidden
trap 'mv "$root/models.hidden" "$root/models"; [ "$platform" = macos ] && hdiutil detach "$work/dmg" >/dev/null || true' EXIT
"$exe" --version
"$exe" --pages "$work/out" "$work/synthetic.jpg" --ai --text English
for f in p1.jpg p2.jpg result.json; do
  test -s "$work/out/synthetic/$f" || { echo "missing $f" >&2; exit 1; }
done
echo "smoke test passed: two pages from the packaged program"
