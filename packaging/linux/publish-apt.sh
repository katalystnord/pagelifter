#!/usr/bin/env bash
# Publishes a released PageLifter .deb to Katalyst Nord's apt server
# (Forgejo's Debian registry: owner sandbranch, suite stable, component main).
#
#   packaging/linux/publish-apt.sh [version]     (default: the latest release)
#
# Run it once the Release workflow has attached the packages to the tag. The
# .deb is downloaded from the GitHub release and checked against the checksum
# GitHub lists for it, so apt and GitHub serve the same file. A version already on
# the server is left alone.
#
# Needs gh, jq, curl and dpkg-deb, and a login for the server in ~/.netrc
# (a token with the package scope).
set -euo pipefail
repo=katalystnord/pagelifter
forge=https://git.katalyst.now
owner=sandbranch
suite=stable
component=main

fail() { echo "publish-apt: $*" >&2; exit 1; }
for tool in gh jq curl dpkg-deb sha256sum; do
  command -v "$tool" >/dev/null || fail "$tool is not installed"
done

version=${1:-$(gh release view -R "$repo" --json tagName --jq .tagName)}
version=${version#v}
file="pagelifter_${version}_amd64.deb"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

status() {
  curl -sS -m 30 --netrc -o /dev/null -w '%{http_code}' \
    "$forge/api/v1/packages/$owner/debian/pagelifter/$version"
}
case "$(status)" in
  200) echo "pagelifter $version: already on the apt server"; exit 0 ;;
  404) ;;
  401 | 403) fail "the server refused the login in ~/.netrc" ;;
  *) fail "unexpected answer from $forge" ;;
esac

gh release download "v$version" -R "$repo" -p "$file" -D "$tmp"
want=$(gh release view "v$version" -R "$repo" --json assets |
  jq -r --arg f "$file" '.assets[] | select(.name == $f) | .digest // empty')
[ -n "$want" ] || fail "GitHub lists no checksum for $file"
sum=$(sha256sum "$tmp/$file" | cut -d' ' -f1)
[ "$want" = "sha256:$sum" ] || fail "$file does not match its checksum on GitHub"
[ "$(dpkg-deb -f "$tmp/$file" Package)" = pagelifter ] || fail "$file is not the pagelifter package"
[ "$(dpkg-deb -f "$tmp/$file" Version)" = "$version" ] || fail "$file holds another version"

curl -fsS --netrc --upload-file "$tmp/$file" \
  "$forge/api/packages/$owner/debian/pool/$suite/$component/upload" >/dev/null
[ "$(status)" = 200 ] || fail "uploaded, but the server does not list pagelifter $version"
echo "pagelifter $version: published (sha256 $sum)"
