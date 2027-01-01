#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
usage() {
    echo 'Usage: ./install.sh [--check] [--driver] | --build | --remove'
    echo 'Default: application only. --driver adds the experimental E20 DKMS module.'
}
fail() { echo "$*" >&2; exit 1; }
driver=0 check=0
for opt in "$@"; do
    case "$opt" in
        --driver) driver=1 ;;
        --check) check=1 ;;
        --help|-h) usage; exit 0 ;;
        --build|--remove) [[ $# == 1 ]] || { usage; exit 2; } ;;
        *) usage; exit 2 ;;
    esac
done
[[ $EUID != 0 && $(uname -s) == Linux && $(uname -m) == x86_64 ]] || fail 'Run as a normal user on Linux x86_64.'
arch=0
if [[ -f packages.sha256 ]]; then
    arch=1
    release=@PACKAGE_RELEASE@
    app_pkg=./xmg-neo-e20-control-center-$release-x86_64.pkg.tar.zst
    driver_pkg=./xmg-e20-dkms-@DRIVER_RELEASE@-x86_64.pkg.tar.zst
    sha256sum --strict -c packages.sha256
    for part in "$app_pkg" "$driver_pkg" packaging/layout.py; do
        [[ -f "$part" && ! -L "$part" ]] || fail "Invalid file: $part"
        grep -Fqx "$(sha256sum "$part")" packages.sha256 || fail "Missing checksum: $part"
    done
fi
admin() { sudo /usr/bin/python3 -IB packaging/layout.py "$@"; }
case ${1:-} in
    --remove)
        (( !arch )) || fail 'Use pacman -R for native packages. See INSTALL.md.'
        [[ ! -e /etc/xmg-e20-boot.conf && ! -e /etc/xmg-e20-keyboard-boot.conf ]] || fail 'Disable XMG startup before removal. See INSTALL.md.'
        admin remove
        sudo systemctl daemon-reload
        echo 'Removed. Reboot to unload the module. Personal settings were kept.'
        exit ;;
    --build)
        (( !arch )) || fail 'Use --build in the source archive.'
        exec packaging/build.sh ;;
esac
need() { command -v "$1" >/dev/null || fail "Missing command: $1"; }
for cmd in sudo python3 busctl timeout pkexec pkcheck systemctl; do need "$cmd"; done
if (( arch )); then
    need pacman
    if pacman -Qq xmg-control-center >/dev/null 2>&1; then
        fail 'Found xmg-control-center. Verify its origin before migrating the local E20 package. See INSTALL.md.'
    fi
else
    for cmd in curl cosign xdg-open cargo rustc cmake c++ desktop-file-validate xmllint node dbus-daemon pkg-config; do need "$cmd"; done
    pkg-config --exists gtk+-3.0 webkit2gtk-4.1 || fail 'GTK 3 and WebKitGTK 4.1 development files required.'
    python3 -c 'import sys; sys.exit(sys.version_info < (3,11))' || fail 'Python 3.11+ required.'
fi
conflicts=0
paths=(/etc/xmg-e20-keyboard-boot.conf /etc/xmg-e20-boot.conf /etc/systemd/system/multi-user.target.wants/xmg-e20-boot.service
       "$HOME"/.local/bin/xmg-{control-center,profile-osd}
       "$HOME"/.local/share/applications/xmg-{control-center,profile-osd}.desktop
       "${XDG_CONFIG_HOME:-$HOME/.config}"/autostart/xmg-{control-center-restore,control-center-tray,profile-osd}.desktop
       /usr/local/bin/xmg-{control-center,profile-osd}
       /etc/udev/rules.d/70-xmg-control-center-rgb.rules /var/lib/xmg-control-center/installed.json)
if (( driver )); then
    paths+=(/usr/src/xmg-e20-* /usr/local/lib/xmg-control-center/e20-* /var/lib/dkms/xmg-e20
            /etc/{modules-load.d,modprobe.d}/xmg-e20.conf /etc/xmg-e20.user)
fi
targets=$(python3 -IB packaging/layout.py list "$driver")
while read -r item; do paths+=("$item"); done <<< "$targets"
for item in "${paths[@]}"; do
    if [[ -e "$item" || -L "$item" ]]; then
        echo "Existing installation: $item" >&2
        conflicts=1
    fi
done
(( !conflicts )) || fail 'Stopped before installation. Review the existing files first. See INSTALL.md.'
if (( driver )); then
    matches() { [[ -r /sys/class/dmi/id/$1 && $(cat "/sys/class/dmi/id/$1") == "$2" ]] || fail "Unsupported E20 hardware or firmware: $1"; }
    matches sys_vendor SchenkerTechnologiesGmbH
    matches product_name 'XMG NEO (CML/E20)'
    matches board_name GMxMPxW
    matches board_vendor NB02
    matches bios_version N.1.06
    matches ec_firmware_release 1.18
    for cmd in dkms make; do need "$cmd"; done
    kernel=$(uname -r)
    [[ -r /lib/modules/$kernel/build/.config ]] || fail "Install headers for $kernel."
fi
if (( check )); then echo 'Preliminary checks passed. No changes made.'; exit; fi
if (( driver )); then
    driver_version=$(python3 -IB packaging/layout.py module-version)
    tmp=$(mktemp -d)
    trap 'rm -rf -- "$tmp"' EXIT
    if (( arch )); then
        bsdtar -xf "$driver_pkg" -C "$tmp" usr/src
        module="$tmp/usr/src/xmg-e20-$driver_version"
    else
        sources=$(python3 -IB packaging/layout.py module-files)
        mapfile -t driver_sources <<< "$sources"
        cp -- "${driver_sources[@]}" "$tmp/"
        module="$tmp"
    fi
    (cd "$module" && bash build-module.sh "$kernel")
fi
if (( arch )); then
    packages=("$app_pkg")
    if (( driver )); then packages+=("$driver_pkg"); fi
    sudo pacman -U "${packages[@]}"
    if (( driver )); then
        LC_ALL=C dkms status "xmg-e20/$driver_version" -k "$kernel" | grep -q ': installed' || fail 'Verify DKMS installation before reboot. See INSTALL.md.'
        admin grant
    fi
else
    packaging/build.sh
    args=(install)
    if (( driver )); then args+=(--driver); fi
    admin "${args[@]}"
    sudo systemctl daemon-reload
fi
echo 'Installed. Reboot to activate device permissions and autostart. Launch xmg-control-center as your normal user.'
