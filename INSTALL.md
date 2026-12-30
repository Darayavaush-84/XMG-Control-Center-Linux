# Installing XMG Control Center 0.6.3

[Quick start](README.md#installation) · [First install](#first-install) · [Upgrade](#upgrading) · [Remove](#removal) · [Personal settings](#personal-settings)

Choose one installation method and use it for the whole lifecycle.

| Method | First install | Upgrade | Removal |
| --- | --- | --- | --- |
| Arch Linux or CachyOS bundle | `install.sh` calls pacman | `pacman -U` | `pacman -R` |
| Build from the project source archive | `install.sh` builds locally | Remove the old version first | Matching source installer with `--remove` |

The commands below assume Bash. Start with `bash` if your login shell is Fish. Use a regular account with sudo access. Never launch the GUI or the installer as root.

## Check the laptop first

The optional **experimental** xmg_e20 0.3.1 module talks directly to the embedded controller. A driver fault can hang the machine. Do not run another controller manager alongside it. Check these values before installing the driver.

```sh
cat /sys/class/dmi/id/{sys_vendor,product_name,board_vendor,board_name,bios_version,ec_firmware_release}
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

If the identifiers differ, stop before installing the driver. Choosing the app alone still installs the desktop and keyboard access rules. The hardware profile button indicator and XMG-specific fan readings need the matching module.

## Verify the download

The [Arch quick start](README.md#installation) downloads and verifies the bundle automatically. For a manual download, install Cosign 3 and GNU coreutils from a trusted source. On an up-to-date Arch system use `sudo pacman -S --needed cosign coreutils`. From the [0.6.3 release](https://github.com/Darayavaush-84/XMG-Control-Center-Linux/releases/tag/v0.6.3) download **SHA256SUMS**, **SHA256SUMS.sigstore.json** and one project archive into a new, empty folder.

* **Arch Linux or CachyOS** uses `xmg-neo-e20-control-center-0.6.3-arch-x86_64.tar.gz`.
* **Building from source** uses `xmg-neo-e20-control-center-0.6.3-source.tar.gz`. GitHub's automatic source snapshots have different checksums.

Run both checks from that folder before extracting anything.

```sh
cosign verify-blob --bundle SHA256SUMS.sigstore.json \
  --certificate-identity 'https://github.com/Darayavaush-84/XMG-Control-Center-Linux/.github/workflows/release.yml@refs/tags/v0.6.3' \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com SHA256SUMS &&
  sha256sum --check --strict --ignore-missing SHA256SUMS
```

Continue only if the signature verifies **and the exact archive you chose reports OK**. The command skips other files listed in the manifest. The same check covers the optional PKGBUILD. For later versions use the corresponding tag and filenames. The signature authenticates the manifest submitted by the project's release workflow. The binaries are built separately. If verification fails, stop. Check that the tag, signature bundle, manifest and archive all belong to the same release.

Extract **only the verified archive**. Choose the matching pair of commands in the directory containing the download.

**Arch bundle**

```bash
tar -xzf xmg-neo-e20-control-center-0.6.3-arch-x86_64.tar.gz &&
  cd xmg-neo-e20-control-center-0.6.3-arch-x86_64
```

**Source archive**

```bash
tar -xzf xmg-neo-e20-control-center-0.6.3-source.tar.gz &&
  cd xmg-neo-e20-control-center-0.6.3
```

Keep the original source directory or its verified archive. The source uninstaller checks the file list for that version.

## Requirements

Use a regular local account on x86_64 Linux with systemd, sudo and polkit. KDE Plasma 6 on Wayland is the reference desktop. PowerDevil provides screen brightness control. Linux profile sync needs a Power Profiles service on D-Bus. NVIDIA monitoring needs NVML from the NVIDIA driver.

* **Arch bundle.** The installer needs Bash, Python 3.11+, pacman, pkexec and bsdtar (libarchive). Pacman resolves application dependencies including WebKitGTK 4.1, GTK 3, libayatana-appindicator, curl, xdg-utils and Cosign.
* **Driver.** Install DKMS, build tools and matching headers for each installed kernel. Examples include `base-devel`, `dkms`, `linux-cachyos-headers` and `linux-cachyos-lts-headers` on CachyOS. Use `linux-headers` for the standard Arch kernel. Clang-built kernels also need clang, llvm and lld.
* **Source.** Use a writable system installation, recent stable Rust and Cargo, C and C++17 compilers, make, pkg-config, CMake 3.18+, GTK 3 and WebKitGTK 4.1 development files, libayatana-appindicator3, Qt and LayerShellQt 6.6+, OpenGL, Wayland and xkbcommon. Install Bash, Python 3.11+, curl, Cosign 3, xdg-utils, Node.js 22+, dbus-daemon, desktop-file-utils and xmllint. Cargo needs a network connection or a populated cache. Other distributions have not been tested.

For the driver, run `uname -r` and check that `/lib/modules/$(uname -r)/build/.config` exists for that kernel. A readable configuration file alone does not guarantee a successful build. If you have just replaced your kernel and its headers, reboot into the matching kernel before installing. [Arch and CachyOS package commands](README.md#installation)

## First install

From the extracted folder, choose one of the following. Both methods check for conflicting files first. If an installation already exists, follow [Upgrading](#upgrading).

**App only**

```sh
./install.sh --check && ./install.sh
```

**App and experimental driver**

```sh
./install.sh --check --driver && ./install.sh --driver
```

The first command only checks prerequisites and conflicts. The second tests the module build for the running kernel if selected, then requests administrator access for installation. Installing individual packages with pacman directly skips the installer's preflight and account registration.

### What changes on disk

The app installs a udev rule for the active local session to access the ITE keyboard (048d:6004, revision 0003, interface 01). The driver enables restricted controls and registers the installing account in `/etc/xmg-e20.user`. An active local session for that account can change profiles and select preset CPU limits. Some actions, including a fan curve trial, still require administrator approval.

The app adds desktop entries in `/etc/xdg/autostart`. The optional driver installs its module sources under `/usr/src/xmg-e20-0.3.1` and loads at boot. The source installer records its files in `/var/lib/xmg-control-center/installed.json`.

### Verify the installation

Check `dkms status` before rebooting with the driver. If a build failed, inspect the build log under `/var/lib/dkms/xmg-e20/0.3.1` and correct the kernel headers. Pacman may already have registered the package. A failed source install can retain module sources if DKMS cleanup fails. After resolving the DKMS error, retry `./install.sh --remove` from the same source folder.

Reboot after installation. Run `xmg-control-center --diagnose`, then open **XMG Control Center** from Plasma. The tray and indicator start at sign-in. Workload switching and restoring personal settings are opt-in.

With the driver installed, compare the app version, indicator version and **loaded module** after reboot.

```sh
xmg-control-center --version
xmg-profile-osd --version
cat /sys/module/xmg_e20/version
```

For this release the first two report 0.6.3 and the third reports 0.3.1. The DKMS package version follows the app, while the kernel module has its own version. If the third command fails, check `dkms status`, `modinfo xmg_e20` and the kernel log for build or signing errors.

## Upgrading

Wait for temporary fan controls to finish, then choose **Quit** in the tray. Closing the window normally leaves the app running. The app can check and download updates without administrator privileges. It never installs them automatically.

For a pacman installation, verify the new bundle as above. Check which packages you have with `pacman -Q xmg-neo-e20-control-center` and `pacman -Q xmg-e20-dkms`. The second package is optional. From the extracted bundle, use the example matching your installation. These filenames apply to 0.6.3-1.

**App only**, including installations that already have module 0.3.1 from package 0.6.1-1.

```sh
sha256sum --strict -c packages.sha256 &&
  sudo pacman -U ./xmg-neo-e20-control-center-0.6.3-1-x86_64.pkg.tar.zst
```

**App and existing driver**, in one transaction.

```sh
sha256sum --strict -c packages.sha256 &&
  sudo pacman -U ./xmg-neo-e20-control-center-0.6.3-1-x86_64.pkg.tar.zst ./xmg-e20-dkms-0.6.3-1-x86_64.pkg.tar.zst
```

Sign out and back in to restart the KDE indicator. If you updated the driver, check DKMS and reboot. The AUR package named `xmg-control-center` targets a different laptop. Check the origin of any existing installation before migrating.

For a source installation, remove the previous version with its own installer first. Personal preferences remain in your home directory.

## Removal

### Before you uninstall

1. Connect AC power. Turn off workload switching and end any trial with **Restore**. Confirm automatic fan control has resumed before choosing **Balanced**. If recovery is still pending, avoid further controller commands and reboot.
2. If enabled, turn off **Lighting → Keep keyboard backlight on** and disable **Before login** settings under **Settings → Startup and login**. Do this before removing the helpers. If the GUI is unavailable, the equivalent commands are `sudo /usr/lib/xmg-control-center/e20-advanced keyboard:off` for the keyboard and `sudo /usr/lib/xmg-control-center/e20-boot disable` for system startup. Use only the commands for features you enabled.
3. Choose **Quit** from the tray. Closing the window can leave the app running.

### Arch Linux and CachyOS

Use **one** command. Review the package list before confirming.

| What to remove | Command |
| --- | --- |
| App, KDE indicator and driver | `sudo pacman -R xmg-neo-e20-control-center xmg-e20-dkms` |
| App and KDE indicator | `sudo pacman -R xmg-neo-e20-control-center` |
| Driver only | `sudo pacman -R xmg-e20-dkms` |

Removing only the app leaves an installed driver configured to load at boot. Removing only the driver disables controls that depend on it. If you removed the driver, the installer-created `/etc/xmg-e20.user` can remain. Compare its contents with your account before removing it.

```sh
id -u
id -un
cat /etc/xmg-e20.user
```

Only if this installer created the file and its single line matches your `UID:username`, remove it with `sudo rm -i -- /etc/xmg-e20.user`. Keep it if the driver is still installed. A leftover registration can block a future first install.

### Source installations

From the same source version you installed, run the following as your regular user.

```sh
./install.sh --remove
```

This removes the components registered together by the source installer, including the account file if created. It stops on a modified file. Use the reported path to investigate before retrying. Do not delete the installation manifest to force removal.

For either installation method, reboot after removing the driver. If you removed only the app, sign out and back in to end the KDE indicator session.

## Personal settings

Uninstallation keeps your profiles, lighting choices, update preferences and Linux power rules. To discard them, first quit the app and end the indicator session. In your file manager, review and move **only** `~/.config/xmg-control-center/` to the trash. If you use an absolute `XDG_CONFIG_HOME`, use its `xmg-control-center/` subdirectory instead. Leave `~/.config/backlight-linux/` alone. Its hardware lock can be shared with the older lighting tool.

## Development

From the source archive, `./install.sh --build` builds and runs tests without installing. On Arch, `packaging/package.sh` builds both archives, PKGBUILD and SHA256SUMS in `dist/0.6.3-1/`. Use a baseline Arch x86-64 build environment. On an optimized host, `XMG_CRT_DIR` can point to a directory containing the generic Arch glibc Scrt1.o. The packaging script checks the KDE indicator's ISA requirement.
