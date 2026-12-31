#!/usr/bin/env bash
# Build the single-file installer next to the standard release artifacts.
set -euo pipefail
version=${1:?Version required}
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]
archive="xmg-neo-e20-control-center-$version-arch-x86_64.tar.gz"
installer="xmg-$version.run"
digest=$(sha256sum "$archive" | cut -d' ' -f1)
grep -Fxq "$digest  $archive" SHA256SUMS
sed "s/@VERSION@/$version/g;s/@SHA256@/$digest/g" "$(dirname "$0")/standalone.in" > "$installer"
cat "$archive" >> "$installer"
chmod 755 "$installer"
# Keep the signed three-file manifest compatible with existing update clients.
sha256sum "$installer" > "$installer.sha256"
