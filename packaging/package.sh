#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
packaging="$PWD/packaging"
ver=$(awk -F '"' '/^version = /{print $2; exit}' Cargo.toml)
[[ $ver =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]
driver_ver=$(awk -F '"' '/^PACKAGE_VERSION=/{print $2; exit}' driver/e20/dkms.conf)
[[ $driver_ver =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]
grep -Fxq "bundled_driver=$driver_ver" setup.sh
grep -Fxq "tool_tag=v$ver" setup.sh
grep -Fxq "DRIVER_VERSION = \"$driver_ver\"" packaging/layout.py
grep -Fxq "pub const DRIVER_VERSION: &str = \"$driver_ver\";" src/e20.rs
for source in driver/e20/core.c driver/observe/xmg_e20_observe.c; do
    grep -Fxq "MODULE_VERSION(\"$driver_ver\");" "$source"
done
grep -Fq "VERSION $ver LANGUAGES" osd/CMakeLists.txt
for helper in driver/e20_{advanced,control,lightbar}.py; do
    grep -Fxq "DRIVER_VERSIONS = (\"0.2.0\", \"0.2.1\", \"0.3.0\", \"0.3.1\", \"$driver_ver\")" "$helper"
done
base=xmg-neo-e20-control-center
name=$base-$ver
release=$ver-$(awk -F= '/^pkgrel=/{print $2; exit}' packaging/PKGBUILD.in)
driver_release=$(awk -F= '/^pkgver=/{v=$2} /^pkgrel=/{print v "-" $2}' packaging/PKGBUILD-dkms.in)
[[ $driver_release =~ ^[0-9]+\.[0-9]+\.[0-9]+-[1-9][0-9]*$ ]]
out="${XMG_DIST_DIR:-$PWD/dist}/$release"
work=$(mktemp -d /tmp/xmg-build.XXXXXXXX)
trap 'rm -rf -- "$work"' EXIT
arch=$name-arch-x86_64
mkdir -p "$work/$arch/packaging"
archive() {
    local output=$1
    shift
    tar --sort=name --owner=0 --group=0 --numeric-owner --mtime="@${SOURCE_DATE_EPOCH:-0}" -czf "$output" "$@"
}
sources=$(python3 -IB packaging/layout.py module-files)
mapfile -t driver_sources <<< "$sources"
archive "$work/$name-source.tar.gz" --transform "s,^,$name/," \
    LICENSE LICENSES/*.txt THIRD_PARTY.txt GUIDE.md CONTRIBUTING.md docs/images/*.png .github/workflows/release.yml .github/workflows/diagnostics.yml .github/workflows/installers.yml .github/workflows/dependencies.yml \
    locales/*.json locales/README.md ui/flags/*.svg Cargo.toml Cargo.lock build.rs tauri.conf.json README.md CHANGELOG.md INSTALL.md NOTICE .gitignore install.sh setup.sh diagnose.py \
    xmg*.desktop xmg-control-center.svg 70-*.rules assets/icon.png ui/index.html ui/neo-15-e20.png ui/*.{css,js} ui/fonts/*.{ttf,txt} tests/*.{js,cjs,json} benchmarks/*.{md,py,cpp} \
    src/*.{rs,py} src/{app,i18n}/*.rs driver/*.{md,py,policy,c} \
    "${driver_sources[@]}" driver/observe/{Kbuild,xmg_e20_observe.c} \
    osd/*.{md,cpp,hpp,desktop,rs} osd/CMakeLists.txt packaging/*.{sh,py,conf,in,service}
if (( $# == 0 )) || [[ $# == 1 && $1 == --audit-only ]]; then
    bash "$packaging/arch-build.sh" "$work/$name-source.tar.gz" "$release" "$out" "$@"
    exit 0
fi
[[ $# == 1 && $1 == --container && -f /.dockerenv && $EUID != 0 && ${CARGO_NET_OFFLINE:-} == true ]] ||
    { echo 'Use packaging/package.sh without arguments.' >&2; exit 1; }
mkdir -p "$out"
hash=$(sha256sum "$work/$name-source.tar.gz" | cut -d' ' -f1)
for recipe in PKGBUILD PKGBUILD-dkms; do
    sed "s/@VERSION@/$ver/g;s/@SHA256@/$hash/g" "packaging/$recipe.in" > "$work/$recipe"
done
cp LICENSE THIRD_PARTY.txt GUIDE.md NOTICE INSTALL.md README.md CHANGELOG.md setup.sh diagnose.py "$work/$arch/"
cp --parents LICENSES/*.txt docs/images/*.png ui/fonts/OFL-*.txt driver/README.md osd/README.md "$work/$arch/"
sed "s/@PACKAGE_RELEASE@/$release/g;s/@DRIVER_RELEASE@/$driver_release/g" install.sh > "$work/$arch/install.sh"
chmod 755 "$work/$arch/install.sh"
cp packaging/layout.py "$work/$arch/packaging/"
cd "$work"
export PACKAGER='XMG Control Center <local@localhost.invalid>'
export PKGDEST=$work BUILDDIR=$work SRCDEST=$work PKGEXT='.pkg.tar.zst'
makepkg --clean --noconfirm
makepkg --clean --noconfirm -p PKGBUILD-dkms
app_pkg="./$base-$release-x86_64.pkg.tar.zst"
metadata=$(bsdtar -xOf "$app_pkg" .PKGINFO)
grep -Fxq "pkgname = $base" <<< "$metadata"
grep -Fxq "pkgbase = $base" <<< "$metadata"
grep -Fxq 'conflict = xmg-control-center' <<< "$metadata"
if grep -Eq '^(provides|replaces) = xmg-control-center([<>=]|$)' <<< "$metadata"; then
    echo "Unexpected alias for the unrelated AUR package" >&2
    exit 1
fi
for lib in kidletime curl cosign xdg-utils libgcc libstdc++ webkit2gtk-4.1 gtk3 libayatana-appindicator; do
    grep -Fxq "depend = $lib" <<< "$metadata" || { echo "Missing dependency: $lib" >&2; exit 1; }
done
if grep -Eq '^depend = gcc-libs([<>=]|$)' <<< "$metadata"; then
    echo "Obsolete dependency: gcc-libs" >&2
    exit 1
fi
bsdtar -xOf "$app_pkg" usr/bin/xmg-profile-osd > osd-check
if LC_ALL=C readelf -n osd-check | grep -E 'ISA needed:.*x86-64-v[234]'; then
    echo "Use a baseline Arch build host or XMG_CRT_DIR with the generic Scrt1.o." >&2
    exit 1
fi
# Only verified packages without the build host inventory enter the bundle.
for pkg in "$app_pkg" "./xmg-e20-dkms-$driver_release-x86_64.pkg.tar.zst"; do
    python3 -IB "$packaging/package_privacy.py" "$pkg" "$arch/${pkg##*/}"
done
(cd "$arch" && sha256sum ./*.pkg.tar.zst packaging/layout.py setup.sh install.sh diagnose.py >packages.sha256)
archive "$arch.tar.gz" "$arch"
sha256sum "$arch.tar.gz" "$name-source.tar.gz" PKGBUILD > SHA256SUMS
install -m644 "$arch.tar.gz" "$name-source.tar.gz" PKGBUILD SHA256SUMS "$out/"
bash "$packaging/standalone.sh" "$ver"
install -m755 "xmg-$ver.run" "$out/"
install -m644 "xmg-$ver.run.sha256" "$out/"
echo "$out"
