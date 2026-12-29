#!/usr/bin/env bash
# Attaches the packages in dist/ to the GitHub release of a tag, making the
# release when it is not there yet. Each platform's build runs this by
# itself, at the same time as the others perhaps, so none waits for another.
# A file already on the release is left alone: the apt server holds the same
# .deb, and a rebuilt one would differ.
#
#   packaging/publish-release.sh TAG        (needs gh, and GH_TOKEN in CI)
set -euo pipefail
cd "$(dirname "$0")/.."
tag=$1
repo=${GITHUB_REPOSITORY:-katalystnord/pagelifter}

there() { gh release view "$tag" -R "$repo" >/dev/null 2>&1; }
# (Another platform may make it between the look and the creation.)
there ||
  gh release create "$tag" -R "$repo" --verify-tag --title "PageLifter $tag" --generate-notes ||
  { sleep 5; there; }

have=$(gh release view "$tag" -R "$repo" --json assets --jq '.assets[].name' | tr -d '\r')
found=
for f in dist/*.deb dist/*.AppImage dist/*.dmg dist/*.zip; do
  [ -f "$f" ] || continue
  found=1
  if grep -qxF "$(basename "$f")" <<<"$have"; then
    echo "$(basename "$f"): already on $tag, left alone"
  else
    gh release upload "$tag" -R "$repo" "$f"
    echo "$(basename "$f"): attached to $tag"
  fi
done
[ -n "$found" ] || { echo "publish-release: no packages in dist/" >&2; exit 1; }
