#!/usr/bin/env bash
# Build from the package source allowlist, without mounting any host directories.
set -euo pipefail
archive=${1:?Source archive required}
release=${2:?Package release required}
output=${3:?Output directory required}
[[ $# == 3 || ( $# == 4 && $4 == --audit-only ) ]] || exit 2
image=docker.io/library/archlinux:base-devel@sha256:5156130a76cb30d6ac51cf4eddc9973337d5f8cf07eb40cea830850fac016f69
[[ $release =~ ^[0-9]+\.[0-9]+\.[0-9]+-[1-9][0-9]*$ && -f $archive ]]
[[ ${SOURCE_DATE_EPOCH:-0} =~ ^[0-9]+$ ]]
[[ ${XMG_JOBS:-2} =~ ^[1-9][0-9]?$ ]]
command -v docker >/dev/null || { echo 'A running Docker engine is required to build release packages.' >&2; exit 1; }
if [[ $# == 3 && -f $output/SHA256SUMS.sigstore.json ]]; then
    echo 'Refusing to overwrite an already signed distribution. Set XMG_DIST_DIR to a fresh directory.' >&2
    exit 1
fi

stage=$(mktemp -d /tmp/xmg-artifacts.XXXXXXXX)
container=
cleanup() {
    if [[ -n $container ]]; then docker rm -f "$container" >/dev/null || true; fi
    rm -rf -- "$stage"
}
trap cleanup EXIT
container=$(docker run --detach --rm --platform linux/amd64 --network bridge \
    --security-opt=no-new-privileges "$image" sleep 5400)
[[ $(docker inspect --format '{{len .Mounts}}' "$container") == 0 ]]
docker exec "$container" bash -ec '
    pacman -Syu --noconfirm --needed base-devel rust cmake python nodejs desktop-file-utils \
        dbus systemd libxml2 gtk3 libayatana-appindicator webkit2gtk-4.1 qt6-base kidletime \
        layer-shell-qt libglvnd curl cosign xdg-utils dkms polkit zstd cargo-audit pyalpm
    useradd -m -s /bin/bash builder
    install -d -o builder -g builder /build
    pacman -Q rust gcc qt6-base webkit2gtk-4.1
'
# Only the declared source files enter the build. Cargo uses a new registry.
builder=(docker exec --user builder --workdir /build --env HOME=/home/builder
         --env CARGO_HOME=/home/builder/.cargo --env LC_ALL=C.UTF-8)
"${builder[@]}" -i "$container" tar --no-same-owner --strip-components=1 -xzf - < "$archive"
# Check the actual build environment. Keep advisory data out of the source tree.
"${builder[@]}" "$container" python3 -IB packaging/audit_arch.py
"${builder[@]}" "$container" cargo audit --deny warnings
"${builder[@]}" "$container" cargo fetch --locked --target x86_64-unknown-linux-gnu
if [[ $# == 4 ]]; then
    echo 'Dependency checks completed. No packages built.'
    exit 0
fi
docker network disconnect bridge "$container"
[[ $(docker inspect --format '{{len .NetworkSettings.Networks}}' "$container") == 0 ]]
echo 'Starting offline build and tests as builder (no network or host mounts).'
"${builder[@]}" --env CARGO_NET_OFFLINE=true --env XMG_JOBS="${XMG_JOBS:-2}" \
    --env SOURCE_DATE_EPOCH="${SOURCE_DATE_EPOCH:-0}" "$container" bash packaging/package.sh --container

version=${release%-*}
name=xmg-neo-e20-control-center-$version
for file in "$name-arch-x86_64.tar.gz" "$name-source.tar.gz" PKGBUILD SHA256SUMS \
            "xmg-$version.run" "xmg-$version.run.sha256"; do
    docker cp "$container:/build/dist/$release/$file" "$stage/$file"
    [[ -s $stage/$file && -f $stage/$file && ! -L $stage/$file ]]
done
(cd "$stage" && sha256sum --strict -c SHA256SUMS && sha256sum --strict -c "xmg-$version.run.sha256")
mkdir -p "$output"
install -m644 "$stage"/* "$output/"
chmod 755 "$output/xmg-$version.run"
echo "$output"
