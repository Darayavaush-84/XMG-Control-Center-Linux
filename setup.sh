#!/usr/bin/env bash
# Bootstrap for the signed Arch bundle. Keep the final invocation after all definitions.
set -euo pipefail
export PATH=/usr/bin:/bin
repo=Darayavaush-84/XMG-Control-Center-Linux
url=https://github.com/$repo
tool_tag=v0.7.5
bundled_driver=0.4.0
diagnostic_channel=diagnostic-manifest
app=xmg-neo-e20-control-center
module=xmg-e20-dkms
work=
fail() { printf 'Stopped: %s\n' "$*" >&2; exit 1; }
confirm() {
    local answer
    read -r -p "$1 [y/N] " answer && [[ $answer == [Yy] || $answer == [Yy][Ee][Ss] ]]
}
download() {
    curl -q --proto '=https' --proto-redir '=https' --connect-timeout 15 --max-time 300 -fsSL "$@"
}
temporary() {
    work=$(mktemp -d /tmp/xmg-setup.XXXXXXXXXX)
}
diagnostic_online() {
    local base="https://raw.githubusercontent.com/$repo" revision digest signature
    download --max-time 25 --max-filesize 262144 "$base/$diagnostic_channel/latest" -o "$work/latest" || return 1
    {
        read -r revision && read -r digest && read -r signature
    } < "$work/latest" || fail 'Incomplete diagnostic manifest.'
    [[ $revision =~ ^[0-9a-f]{40}$ && $digest =~ ^[0-9a-f]{64}$ && -n $signature ]] ||
        fail 'Invalid diagnostic manifest.'
    printf '%s\n%s\n' "$revision" "$digest" > "$work/manifest" || fail 'Cannot stage manifest.'
    printf '%s' "$signature" | base64 --decode > "$work/signature" || fail 'Invalid diagnostic signature.'
    cosign verify-blob --bundle "$work/signature" \
        --certificate-identity "$url/.github/workflows/diagnostics.yml@refs/heads/main" \
        --certificate-oidc-issuer https://token.actions.githubusercontent.com "$work/manifest" ||
        fail 'Diagnostic signature verification failed.'
    # Fetch the signed revision, even if main changed between these two downloads.
    download --max-time 30 --max-filesize 1048576 "$base/$revision/diagnose.py" -o "$work/diagnose.py" || return 1
    [[ $(sha256sum < "$work/diagnose.py") == "$digest  -" ]] || fail 'Diagnostic tool checksum mismatch.'
}
diagnose() {
    local folder= file=
    if [[ -f ${BASH_SOURCE[0]:-} ]]; then
        folder=$(dirname -- "${BASH_SOURCE[0]}")
        if [[ -f $folder/packages.sha256 && -f $folder/diagnose.py && ! -L $folder/diagnose.py ]]; then
            (cd "$folder" && grep -Fxq "$(sha256sum diagnose.py)" packages.sha256) ||
                fail 'Local diagnostic tool checksum mismatch.'
            file=$folder/diagnose.py
        fi
    fi
    temporary
    if ! command -v cosign >/dev/null && [[ -z $file ]]; then
        command -v pacman >/dev/null && confirm 'Install Cosign via pacman to verify the diagnostic tool?' ||
            fail 'Cosign is required for online diagnostics.'
        sudo pacman -S --needed cosign
    fi
    if command -v cosign >/dev/null && command -v curl >/dev/null && diagnostic_online; then
        file=$work/diagnose.py
    elif [[ -n $file ]]; then
        echo 'Online diagnostics unavailable. Using the checked copy in the local bundle.'
    else
        fail 'Diagnostics unavailable. Check your connection or use a verified Arch bundle.'
    fi
    if ! command -v python3 >/dev/null; then
        command -v pacman >/dev/null && confirm 'Install Python via pacman for diagnostics?' || fail 'Python 3 is required.'
        sudo pacman -S --needed python
    fi
    python3 -IB "$file"
}
matches_e20() {
    local d=/sys/class/dmi/id
    [[ $(<"$d/sys_vendor") == SchenkerTechnologiesGmbH &&
       $(<"$d/product_name") == 'XMG NEO (CML/E20)' &&
       $(<"$d/board_vendor") == NB02 && $(<"$d/board_name") == GMxMPxW &&
       $(<"$d/bios_version") == N.1.06 && $(<"$d/ec_firmware_release") == 1.18 ]]
}
installed() { pacman -Qq "$1" >/dev/null 2>&1; }
kernels() {
    local path base
    running=$(uname -r)
    [[ -f /usr/lib/modules/$running/pkgbase ]] || fail 'Running kernel is missing. Reboot into the installed kernel and retry.'
    for path in /usr/lib/modules/*/pkgbase; do
        base=$(<"$path")
        case $base in
            linux|linux-lts|linux-zen|linux-hardened|linux-cachyos|linux-cachyos-lts) ;;
            *) fail 'Unrecognised kernel. Use the manual installation instructions.' ;;
        esac
        headers+=("$base-headers")
        kernel_dirs+=("${path%/pkgbase}")
        if [[ $base == linux-cachyos* ]] || grep -qsx 'CONFIG_CC_IS_CLANG=y' "${path%/pkgbase}/build/.config"; then
            llvm=(clang llvm lld)
        fi
    done
}
resolve_release() {
    local final
    final=$(download -o /dev/null -w '%{url_effective}' "$url/releases/latest")
    tag=${final#"$url/releases/tag/"}
    [[ $final == "$url/releases/tag/$tag" && $tag =~ ^v(0|[1-9][0-9]{0,8})\.(0|[1-9][0-9]{0,8})\.(0|[1-9][0-9]{0,8})$ ]] ||
        fail 'Cannot identify a stable release.'
    bundle=$app-${tag#v}-arch-x86_64
}
fetch_bundle() {
    local file
    printf 'Downloading %s from %s\n' "$tag" "$url"
    for file in SHA256SUMS SHA256SUMS.sigstore.json "$bundle.tar.gz"; do
        download "$url/releases/download/$tag/$file" -o "$file"
    done
    cosign verify-blob --bundle SHA256SUMS.sigstore.json \
        --certificate-identity "$url/.github/workflows/release.yml@refs/tags/$tag" \
        --certificate-oidc-issuer https://token.actions.githubusercontent.com SHA256SUMS
    # Require the exact requested archive even if the signed manifest lists other assets.
    awk -v file="$bundle.tar.gz" 'length($1)==64 && $1 ~ /^[0-9a-f]+$/ && $2==file && NF==2 {print $1 "  " file; n++} END {exit n!=1}' SHA256SUMS > expected.sha256
    sha256sum --strict -c expected.sha256
    tar -xzf "$bundle.tar.gz"
    cd "$bundle"
    [[ -f packages.sha256 && -x install.sh ]] || fail 'Invalid binary bundle.'
}
local_bundle() {
    [[ -f ${BASH_SOURCE[0]:-} ]] || fail 'Run setup.sh from the extracted Arch bundle.'
    cd -- "$(dirname -- "${BASH_SOURCE[0]}")"
    [[ -f packages.sha256 && ! -L packages.sha256 && -x install.sh ]] ||
        fail 'Extract the verified Arch bundle before using --local.'
    tag=$tool_tag
    local -a apps=("./$app-${tag#v}-"*-x86_64.pkg.tar.zst)
    local -a drivers=("./$module-"*-x86_64.pkg.tar.zst)
    [[ ${#apps[@]} == 1 && ${#drivers[@]} == 1 ]] || fail 'Ambiguous local package versions.'
    local part
    for part in "${apps[0]}" "${drivers[0]}" setup.sh install.sh diagnose.py packaging/layout.py; do
        [[ -f "$part" && ! -L "$part" ]] || fail "Invalid bundle file: $part"
        grep -Fxq "$(sha256sum "$part")" packages.sha256 || fail "Missing or incorrect checksum: $part"
    done
    echo 'Using the local Arch bundle. Only continue if you have verified its origin.'
}
# Only the two KDE autostart units in the invoking user's session.
tray_unit='app-xmg\x2dcontrol\x2dcenter\x2dtray@autostart.service'
osd_unit='app-xmg\x2dprofile\x2dosd@autostart.service'
module_path=/sys/module/xmg_e20
wmi_path=/sys/bus/wmi/drivers/xmg-e20
stopped=()
verified=no
previous_app=
previous_module=

fans_idle() {
    [[ -d $module_path ]] || return 0
    local -a nodes=("$wmi_path"/ABBC0F6F-8EA1-11D1-00A0-C90629100000-*/xmg_curve)
    [[ ${#nodes[@]} == 1 && -r ${nodes[0]} && $(<"${nodes[0]}") == idle ]] ||
        fail 'Fan trial active, recovering or unavailable. Wait for automatic control and retry.'
}

stop_components() {
    local unit
    fans_idle
    for unit in "$tray_unit" "$osd_unit"; do
        if systemctl --user is-active --quiet "$unit"; then
            systemctl --user stop "$unit" || fail "Could not stop $unit."
            stopped=("$unit" "${stopped[@]}")
        fi
    done
    # A manually launched instance may outlive both autostart services.
    while true; do
        pgrep -u "$EUID" -x 'xmg-control-cen|xmg-profile-osd' >/dev/null || {
            [[ $? == 1 ]] || fail 'Cannot check for running XMG components.'
            break
        }
        confirm 'XMG is still running. Close it manually, then retry the check?' || exit 0
    done
    fans_idle
}

resume_components() {
    if [[ $verified != yes ]]; then
        # A cancelled transaction can safely return to the previous session.
        if [[ $(pacman -Q "$app") != "$previous_app" || $(pacman -Q "$module") != "$previous_module" ]]; then
            echo 'Package changes are unverified. Check pacman and DKMS before restarting XMG.' >&2
            return
        fi
    else
        [[ -r $module_path/version ]] || return
        local loaded
        loaded=$(<"$module_path/version")
        # Only this release's compatibility list is known to this installer.
        if [[ $loaded != "$expected_driver" ]]; then
            [[ $tag == "$tool_tag" && $loaded =~ ^0\.(2\.[01]|3\.[01])$ ]] || return
        fi
    fi
    systemctl --user daemon-reload || echo 'Could not reload user services.' >&2
    local unit
    for unit in "${stopped[@]}"; do
        systemctl --user start "$unit" && systemctl --user is-active --quiet "$unit" ||
            echo "Could not restart $unit. Sign out and back in." >&2
    done
}

cleanup() {
    local result=$?
    trap - EXIT
    set +e
    if ((${#stopped[@]})); then resume_components; fi
    if [[ -n $work ]]; then rm -rf -- "$work"; fi
    exit "$result"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
trap 'exit 129' HUP

upgrade() {
    local pkg file version found current
    local -A targets=()
    local -a packages=()
    sha256sum --strict -c packages.sha256
    for pkg in "$app" "$module"; do
        local -a files=("./$pkg-"*-x86_64.pkg.tar.zst)
        [[ ${#files[@]} == 1 && -f ${files[0]} && ! -L ${files[0]} ]] || fail 'Missing or ambiguous package.'
        file=${files[0]}
        found=$(pacman -Qp "$file")
        [[ $found == "$pkg "* ]] || fail 'Unexpected package name.'
        version=${found#* }
        [[ $version =~ ^(0|[1-9][0-9]{0,8})\.(0|[1-9][0-9]{0,8})\.(0|[1-9][0-9]{0,8})-[1-9][0-9]{0,8}$ &&
           $file == "./$pkg-$version-x86_64.pkg.tar.zst" ]] || fail 'Unexpected package version.'
        [[ $pkg != "$app" || ${version%-*} == "${tag#v}" ]] || fail 'Unexpected application version.'
        targets[$pkg]=$version
        current=$(pacman -Q "$pkg")
        [[ $current == "$pkg "* ]] || fail 'Cannot identify the installed package.'
        current=${current#* }
        printf '%s  %s -> %s\n' "$pkg" "$current" "$version"
        if [[ $pkg == "$app" ]]; then previous_app="$pkg $current"; else previous_module="$pkg $current"; fi
        case $(vercmp "$version" "$current") in
            1) packages+=("$file") ;;
            0) ;;
            *) fail 'A newer local version is installed. No downgrade.' ;;
        esac
    done
    if (( ${#packages[@]} )); then
        stop_components
        sudo pacman -U "${packages[@]}"
    else
        echo 'Packages are current. Checking the driver for every kernel.'
    fi
    for pkg in "$app" "$module"; do
        [[ $(pacman -Q "$pkg") == "$pkg ${targets[$pkg]}" ]] || fail "Could not confirm $pkg ${targets[$pkg]}."
    done
}
driver_version() {
    # Use the verified payload, not the release number or the loaded module.
    local files=("./$module-"*-x86_64.pkg.tar.zst) entry
    [[ ${#files[@]} == 1 && -f ${files[0]} && ! -L ${files[0]} ]] || fail 'Invalid driver package.'
    entry=$(pacman -Qqlp "${files[0]}" | grep -E '^/usr/src/xmg-e20-[0-9]+\.[0-9]+\.[0-9]+/dkms\.conf$') ||
        fail 'Cannot identify the DKMS module version.'
    [[ $entry =~ ^/usr/src/xmg-e20-([0-9]+\.[0-9]+\.[0-9]+)/dkms\.conf$ ]] || fail 'Ambiguous driver version.'
    expected_driver=${BASH_REMATCH[1]}
    if [[ $tag == "$tool_tag" && $expected_driver != "$bundled_driver" ]]; then
        fail 'Unexpected E20 driver for this release.'
    fi
    echo "Target E20 module $expected_driver"
}
module_ready() {
    local status
    status=$(LC_ALL=C dkms status -m xmg-e20 -k "$1" -v "$expected_driver") || return 1
    [[ $status == "xmg-e20/$expected_driver, $1, x86_64: installed" &&
       $(modinfo -k "$1" -F version xmg_e20) == "$expected_driver" ]]
}
verify_modules() {
    local path kernel
    for path in "${kernel_dirs[@]}"; do
        kernel=${path##*/}
        if ! module_ready "$kernel"; then
            echo "Installing the missing E20 module $expected_driver for $kernel."
            sudo dkms install -m xmg-e20 -v "$expected_driver" -k "$kernel" ||
                fail "DKMS failed for $kernel. Check the build log before rebooting."
            module_ready "$kernel" ||
                fail "DKMS verification failed for $kernel. Check dkms status and the build log before rebooting."
        fi
        echo "Verified xmg-e20/$expected_driver for $kernel"
    done
    if [[ -r $module_path/version ]]; then
        echo "Running module $(<$module_path/version) remains loaded until reboot."
    fi
}
main() {
    [[ $EUID != 0 ]] || fail 'Run as a regular user without sudo.'
    [[ $# -le 1 ]] || fail 'Usage: setup.sh [--check | --diagnose | --local]'
    case ${1:-} in
        --diagnose) diagnose; return ;;
        --check|--local|'') ;;
        *) fail 'Usage: setup.sh [--check | --diagnose | --local]' ;;
    esac
    echo 'XMG Control Center for Linux'
    if ! matches_e20; then
        echo 'Unsupported model or firmware. No driver will be installed.'
        if [[ ${1:-} != --check ]] && confirm 'Run local diagnostics to help me add support?'; then
            diagnose
        fi
        return 0
    fi
    echo 'XMG NEO (CML/E20) / GMxMPxW / BIOS N.1.06 / EC 1.18'
    [[ $(uname -sm) == 'Linux x86_64' ]] && grep -Eq '^ID="?(arch|cachyos)"?$' /etc/os-release ||
        fail 'Automatic installation requires Arch Linux or CachyOS x86_64. See INSTALL.md.'
    for cmd in curl pacman sudo; do command -v "$cmd" >/dev/null || fail "Missing command: $cmd"; done
    if installed xmg-control-center || [[ -e /var/lib/xmg-control-center/installed.json ]]; then
        fail 'Existing source or conflicting installation. See INSTALL.md.'
    fi
    local mode=Install path
    if installed "$app" || installed "$module"; then
        installed "$app" && installed "$module" || fail 'Partial installation. See INSTALL.md before changing the driver.'
        mode=Upgrade
    fi
    local -a headers=() kernel_dirs=() llvm=()
    kernels
    local -a deps=(kmod kidletime cosign coreutils tar gzip libarchive python polkit dkms base-devel "${headers[@]}" "${llvm[@]}")
    printf '%s app and experimental E20 driver. Kernel: %s\nRequired packages: %s\n' "$mode" "$running" "${deps[*]}"
    echo 'The driver accesses the EC. A fault can hang the computer. Do not run competing controller software.'
    echo 'Secure Boot may require module signing. The driver also checks WMI and the EC project at load time.'
    if [[ ${1:-} == --check ]]; then
        printf 'Setup %s includes E20 module %s.\n' "$tool_tag" "$bundled_driver"
        if [[ $mode == Upgrade ]]; then
            pacman -Q "$app" "$module"
            if [[ -r $module_path/version ]]; then
                printf 'Running E20 module %s.\n' "$(<$module_path/version)"
            fi
        fi
        return 0
    fi
    if [[ $mode == Upgrade ]]; then
        command -v pgrep >/dev/null || fail 'Install procps-ng to check running components.'
        fans_idle
        echo 'Save pending edits. Setup will close running KDE XMG services only if packages need upgrading.'
    fi
    if [[ ${1:-} == --local ]]; then
        local_bundle
    else
        resolve_release
    fi
    if [[ $mode == Upgrade ]]; then
        local current
        current=$(pacman -Q "$app" | cut -d' ' -f2)
        [[ $(vercmp "${tag#v}" "${current%-*}") != -1 ]] || fail 'Newer local app detected. No downgrade.'
    fi
    confirm "$mode from release $tag? Pacman will show the transactions." || return 0
    if [[ ${1:-} != --local ]]; then
        temporary
        cd "$work"
    fi
    sudo pacman -S --needed "${deps[@]}"
    for path in "${kernel_dirs[@]}"; do
        [[ -r $path/build/.config ]] || fail "Missing matching headers for ${path##*/}. Check kernel packages before retrying."
    done
    if [[ ${1:-} != --local ]]; then fetch_bundle; fi
    driver_version
    if [[ $mode == Install ]]; then
        ./install.sh --check --driver
        ./install.sh --driver
    else
        upgrade
    fi
    verify_modules
    verified=yes
    if [[ -r $module_path/version && $(<"$module_path/version") == "$expected_driver" ]]; then
        echo 'DKMS verified. The expected E20 module is already loaded.'
    else
        echo 'DKMS verified. Reboot to load the new module, then run xmg-control-center --diagnose.'
    fi
}
if [[ -t 0 || ${1:-} == --check ]]; then
    main "$@"
else
    main "$@" </dev/tty
fi
