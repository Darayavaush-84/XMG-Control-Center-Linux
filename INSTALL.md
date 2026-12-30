# Installing XMG Control Center 0.6.3

## Check the laptop first

The optional **experimental** xmg_e20 0.3.1 module talks directly to the embedded controller. A driver fault can hang the machine. Do not run another controller manager alongside it. Check these values before installing the driver.

```sh
cd /sys/class/dmi/id && cat sys_vendor product_name board_vendor board_name bios_version ec_firmware_release
```

```text
SchenkerTechnologiesGmbH
XMG NEO (CML/E20)
NB02
GMxMPxW
N.1.06
1.18
```

At load time the module also checks the WMI interface and EC project 15. Do not bypass these checks. Differences in RAM or storage alone should be fine. Only the configuration in [the hardware table](README.md#tested-hardware) has been tested. Secure Boot may require DKMS module signing through your distribution.

## Verify the download

Install Cosign 3 and GNU coreutils from a trusted source. On an up-to-date Arch system use `sudo pacman -S --needed cosign coreutils`. From the [0.6.3 release](https://github.com/Darayavaush-84/XMG-Control-Center-Linux/releases/tag/v0.6.3) download **SHA256SUMS**, **SHA256SUMS.sigstore.json** and one project archive into a new, empty folder.

* **Arch Linux or CachyOS** uses `xmg-neo-e20-control-center-0.6.3-arch-x86_64.tar.gz`.
* **Building from source** uses `xmg-neo-e20-control-center-0.6.3-source.tar.gz`. GitHub's automatic source snapshots have different checksums.

Run both checks from that folder before extracting anything.

```sh
cosign verify-blob --bundle SHA256SUMS.sigstore.json \
  --certificate-identity 'https://github.com/Darayavaush-84/XMG-Control-Center-Linux/.github/workflows/release.yml@refs/tags/v0.6.3' \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com SHA256SUMS &&
  sha256sum --check --strict --ignore-missing SHA256SUMS
```

Continue only if the signature verifies **and the exact archive you chose reports OK**. The command skips other files listed in the manifest. The same check covers the optional PKGBUILD. For later versions use the corresponding tag and filenames. The signature authenticates the manifest submitted by the project's release workflow. The binaries are built separately.

## Requirements

Use a regular local account on x86_64 Linux with systemd, sudo and polkit. KDE Plasma 6 on Wayland is the reference desktop. PowerDevil provides screen brightness control. Linux profile sync needs a Power Profiles service on D-Bus. NVIDIA monitoring needs NVML from the NVIDIA driver.

* **Arch bundle.** The installer needs Bash, Python 3.11+, pacman and pkexec. Pacman resolves application dependencies including WebKitGTK 4.1, GTK 3, libayatana-appindicator, curl, xdg-utils and Cosign.
* **Driver.** Install DKMS, build tools and matching headers for each installed kernel. Examples include `base-devel`, `dkms`, `linux-cachyos-headers` and `linux-cachyos-lts-headers` on CachyOS. Use `linux-headers` for the standard Arch kernel. Clang-built kernels also need clang, llvm and lld.
* **Source.** Use a writable system installation, recent stable Rust and Cargo, C and C++17 compilers, make, pkg-config, CMake 3.18+, GTK 3 and WebKitGTK 4.1 development files, libayatana-appindicator3, Qt and LayerShellQt 6.6+, OpenGL, Wayland and xkbcommon. Install Bash, Python 3.11+, curl, Cosign 3, xdg-utils, Node.js 22+, dbus-daemon, desktop-file-utils and xmllint. Cargo needs a network connection or a populated cache. Other distributions have not been tested.

## First install

Extract the verified archive, enter its folder and run as your normal user. For the app and KDE indicator alone, omit `--driver` from **both** commands.

```sh
./install.sh --check --driver
./install.sh --driver
```

The first command only checks prerequisites and conflicts. The second tests the module build for the running kernel if selected, then requests administrator access for installation. The app installs a udev rule for the active local session to access the ITE keyboard (048d:6004, revision 0003, interface 01). The driver enables restricted controls and registers the installing account in `/etc/xmg-e20.user`. An active local session for that account can change profiles and select preset CPU limits. Some actions, including a fan curve trial, still require administrator approval.

Check `dkms status` before rebooting with the driver. If a build failed, inspect the build log under `/var/lib/dkms/xmg-e20/0.3.1` and correct the kernel headers. Pacman may already have registered the package. A failed source install can retain module sources if DKMS cleanup fails. After resolving the DKMS error, retry `./install.sh --remove` from the same source folder.

Reboot after installation. Run `xmg-control-center --diagnose`, then open **XMG Control Center** from Plasma. The tray and indicator start at sign-in. Workload switching and restoring personal settings are opt-in.

## Upgrading

Wait for temporary fan controls to finish, then choose **Quit** in the tray. Closing the window normally leaves the app running. The app can check and download updates without administrator privileges. It never installs them automatically.

For a pacman installation, verify the new bundle as above. From its extracted directory run the following for an existing app and driver installation.

```sh
sha256sum --strict -c packages.sha256 &&
  sudo pacman -U ./xmg-neo-e20-control-center-0.6.3-1-x86_64.pkg.tar.zst ./xmg-e20-dkms-0.6.3-1-x86_64.pkg.tar.zst
```

Omit the second package if you only have the app or already run the 0.3.1 module from package 0.6.1-1. Sign out and back in to restart the KDE indicator. If you updated the driver, check DKMS and reboot. The AUR package named `xmg-control-center` targets a different laptop. Check the origin of any existing installation before migrating.

For a source installation, remove the previous version with its own installer first. Personal preferences remain in your home directory.

## Removal

Return to automatic fans and Balanced. Disable the keyboard keep-awake option, and disable any pre-login configuration you enabled before quitting. The corresponding administrator commands are `sudo /usr/lib/xmg-control-center/e20-advanced keyboard:off` and `sudo /usr/lib/xmg-control-center/e20-boot disable`.

* With pacman use `sudo pacman -R xmg-neo-e20-control-center xmg-e20-dkms`, omitting the driver if absent. Remove `/etc/xmg-e20.user` only if the installer created it for your account.
* For source installations run `./install.sh --remove` from the matching source version. Removal stops if installed files have changed.

Reboot to unload the module. Personal settings are preserved.

## Development

From the source archive, `./install.sh --build` builds and runs tests without installing. On Arch, `packaging/package.sh` builds both archives, PKGBUILD and SHA256SUMS in `dist/0.6.3-1/`. Use a baseline Arch x86-64 build environment. On an optimized host, `XMG_CRT_DIR` can point to a directory containing the generic Arch glibc Scrt1.o. The packaging script checks the KDE indicator's ISA requirement.
