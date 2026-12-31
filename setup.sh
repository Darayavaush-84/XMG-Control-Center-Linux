#!/usr/bin/env bash
# Bootstrap for the signed Arch bundle. Keep the final invocation after all definitions.
set -euo pipefail
export PATH=/usr/bin:/bin
repo=Darayavaush-84/XMG-Control-Center-Linux
url=https://github.com/$repo
tool_tag=v0.6.5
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
    trap 'rm -rf -- "$work"' EXIT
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
    local -a drivers=("./$module-${tag#v}-"*-x86_64.pkg.tar.zst)
    [[ ${#apps[@]} == 1 && ${#drivers[@]} == 1 ]] || fail 'Ambiguous local package versions.'
    local part
    for part in "${apps[0]}" "${drivers[0]}" setup.sh install.sh diagnose.py packaging/layout.py; do
        [[ -f "$part" && ! -L "$part" ]] || fail "Invalid bundle file: $part"
        grep -Fxq "$(sha256sum "$part")" packages.sha256 || fail "Missing or incorrect checksum: $part"
    done
    echo 'Using the local Arch bundle. Only continue if you have verified its origin.'
}
upgrade() {
    local pkg file version found
    local -a packages=()
    sha256sum --strict -c packages.sha256
    for pkg in "$app" "$module"; do
        local -a files=("./$pkg-${tag#v}-"*-x86_64.pkg.tar.zst)
        [[ ${#files[@]} == 1 && -f ${files[0]} ]] || fail 'Missing or ambiguous package.'
        file=${files[0]}
        found=$(pacman -Qp "$file")
        [[ $found == "$pkg "* ]] || fail 'Unexpected package name.'
        version=${found#* }
        [[ $version == "${tag#v}-"* ]] || fail 'Unexpected package version.'
        case $(vercmp "$version" "$(pacman -Q "$pkg" | cut -d' ' -f2)") in
            1) packages+=("$file") ;;
            0) ;;
            *) fail 'A newer local version is installed. No downgrade.' ;;
        esac
    done
    if (( ! ${#packages[@]} )); then echo 'Already up to date.'; exit 0; fi
    sudo pacman -U "${packages[@]}"
}
verify_modules() {
    local path status
    for path in "${kernel_dirs[@]}"; do
        status=$(LC_ALL=C dkms status -m xmg-e20 -k "${path##*/}")
        [[ $status == xmg-e20/* && $status == *': installed' ]] ||
            fail "DKMS verification failed for ${path##*/}. Check dkms status and the build log before rebooting."
    done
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
    local -a deps=(cosign coreutils tar gzip libarchive python polkit dkms base-devel "${headers[@]}" "${llvm[@]}")
    printf '%s app and experimental E20 driver. Kernel: %s\nRequired packages: %s\n' "$mode" "$running" "${deps[*]}"
    echo 'The driver accesses the EC. A fault can hang the computer. Do not run competing controller software.'
    echo 'Secure Boot may require module signing. The driver also checks WMI and the EC project at load time.'
    [[ ${1:-} != --check ]] || return 0
    if [[ $mode == Upgrade ]]; then
        echo 'Finish fan trials and quit the tray before continuing. Settings will be kept.'
        command -v pgrep >/dev/null || fail 'Install procps-ng to check for a running app.'
        while pgrep -x xmg-control-cen >/dev/null || pgrep -f '^(/usr/bin/)?xmg-control-center( |$)' >/dev/null; do
            confirm 'Control Center is running. Choose Quit in the tray, then retry the check?' || return 0
        done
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
    if [[ $mode == Install ]]; then
        ./install.sh --check --driver
        ./install.sh --driver
    else
        upgrade
    fi
    verify_modules
    echo 'DKMS verified. Reboot when ready, then run xmg-control-center --diagnose.'
}
if [[ -t 0 || ${1:-} == --check ]]; then
    main "$@"
else
    main "$@" </dev/tty
fi
