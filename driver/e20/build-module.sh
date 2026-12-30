#!/usr/bin/env bash
set -euo pipefail
version=${1:?Indicare la versione del kernel}
[[ $version =~ ^[0-9][A-Za-z0-9._+-]*$ ]] || exit 2
headers="/lib/modules/$version/build"
[[ -r "$headers/.config" ]] || { echo "Mancano gli header per $version." >&2; exit 1; }
compiler=()
if grep -qx 'CONFIG_CC_IS_CLANG=y' "$headers/.config"; then
    compiler=(LLVM=1)
fi
exec make -j1 -C "$headers" M="$PWD" "${compiler[@]}" W=1 modules
