# Installing XMG Control Center 0.6.5

[Quick start](README.md#installation) · [First install](#first-install) · [Upgrade](#upgrading) · [Remove](#removal) · [Personal settings](#personal-settings)

Keep using the same packaging method for updates and removal.

| Method | First install | Upgrade | Removal |
| --- | --- | --- | --- |
| Arch Linux or CachyOS | Automatic setup or the verified bundle | Automatic setup for both packages, or `pacman -U` | `pacman -R` |
| Build from the project source archive | `install.sh` builds locally | Remove the old version first | Matching source installer with `--remove` |

The commands below assume Bash. Start with `bash` if your login shell is Fish. Use a regular account with sudo access. Never launch the GUI or the installer as root.

## Automatic installation

The [one-line installer](README.md#installation) runs the current setup script from the main branch. It downloads the latest stable Arch bundle and checks the signed manifest and the archive digest. Run it as your regular user. It supports a first installation of both packages or an upgrade when both are already installed through pacman. For an app-only or source installation, follow the manual instructions below.

If you have already verified and extracted the Arch bundle, run `bash setup.sh --local` in that directory. Use `bash setup.sh --check` to preview compatibility without installing anything.

### Verify the setup script before running it

For a fixed version of the installer, use the following command from a trusted copy of this guide. It verifies the SHA-256 digest of `setup.sh` from tag `v0.6.5` before running it. The installer still selects the latest stable release.

```bash
bash -c 'set -e; d=$(mktemp -d /tmp/xmg.XXXXXXXX); trap "rm -f $d/setup.sh; rmdir $d" EXIT; curl -qfsS https://raw.githubusercontent.com/Darayavaush-84/XMG-Control-Center-Linux/v0.6.5/setup.sh -o "$d/setup.sh"; echo "955811ec62541e9c14a62baf351b8f5e5e579f3c5648e1a0973290b5eecbf865  $d/setup.sh" | sha256sum -c -; bash "$d/setup.sh"'
```

## Single-file installer

From the directory containing a trusted copy of `xmg-0.6.5.run`, run `bash xmg-0.6.5.run`. It includes the app, driver and diagnostic tool. Pacman may download missing dependencies. Add `--check` for a preview or `--diagnose` for diagnostics only. The installer checks its embedded archive. The separate `.run.sha256` file detects transfer errors. The signed release manifest covers the two archives and PKGBUILD only.

## Hardware diagnostics

Run `python3 -IB diagnose.py` from a writable directory on Linux with Python 3.11 or later. You can also use `bash setup.sh --diagnose`. Run as a regular user. For an unattended local inventory, run `python3 -IB diagnose.py --inventory-only`. Use `--output DIRECTORY` to choose an existing parent directory.

The inventory works without an XMG driver. It records selected board and firmware fields, CPU and graphics hardware, WMI interfaces, ACPI metadata, ITE and internal HID identifiers, power limits, battery status, lighting, thermal and fan readings exposed by Linux. If ACPI tables are restricted, an optional sudo prompt runs only the system checksum tool on DSDT and SSDT files. The report excludes raw tables, firmware images, system UUIDs, serial numbers, network addresses, log files and typed text. WMI GUIDs identify firmware interfaces.

After inventory, choose whether to run guided observations. Record an idle reference first. Try the physical profile button up to three times, keyboard and screen brightness, the light bar, AC disconnection and reconnection, another dedicated function button and manual suspend and resume. Skip any step you cannot perform safely. Save work before suspend. Restore the original mode, lighting and power connection yourself. The tool never sends EC commands, listens for keystrokes, changes settings or triggers suspend.

ACPI monitoring starts before inventory and ends before the files are saved, including time spent at prompts. It requires Linux `genl` and ACPI multicast access. Inventory-only runs cover only the collection period. Linux may not expose every button or lid transition. The report distinguishes an unavailable or interrupted monitor from a session with no notifications. Unknown sources use a generic category and an 8-bit notification code. Raw payloads and arbitrary device names are excluded.

Wait for the action instruction, perform the step and press Enter. Each completed step compares notifications during the baseline, the action until Enter and the observation period afterwards. Counts cover different durations. The report includes the duration of each phase. A notification alone cannot identify the setting that changed. Session times include suspend time. Sensor times are relative to the start of the action and exclude suspend time. Discarding a step removes its notifications. Ctrl+C during guided tests saves completed steps.

Review the three files in the private report folder before sharing the ZIP.

* `summary.txt` lists notification counts by phase and changes in readings.
* `report.json` contains hardware information, sensor timelines, optional visual feedback and per-test comparisons.
* `acpi-events.json` holds the session timeline, including WMI, battery, AC adapter, display, lid and special button notifications. It retains up to 4,096 notifications and counts excess events.

Hardware combinations and firmware hashes can still distinguish configurations. The optional GitHub link opens a public issue form with generic text. No report is sent. Attach the ZIP manually only if you are comfortable publishing its contents.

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

The [Arch quick start](README.md#installation) downloads and verifies the bundle automatically. For a manual download, install Cosign 3 and GNU coreutils from a trusted source. On an up-to-date Arch system use `sudo pacman -S --needed cosign coreutils`. From the [0.6.5 release](https://github.com/Darayavaush-84/XMG-Control-Center-Linux/releases/tag/v0.6.5) download **SHA256SUMS**, **SHA256SUMS.sigstore.json** and one project archive into a new, empty folder.

* **Arch Linux or CachyOS** uses `xmg-neo-e20-control-center-0.6.5-arch-x86_64.tar.gz`.
* **Building from source** uses `xmg-neo-e20-control-center-0.6.5-source.tar.gz`. GitHub's automatic source snapshots have different checksums.

Run both checks from that folder before extracting anything.

```sh
cosign verify-blob --bundle SHA256SUMS.sigstore.json \
  --certificate-identity 'https://github.com/Darayavaush-84/XMG-Control-Center-Linux/.github/workflows/release.yml@refs/tags/v0.6.5' \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com SHA256SUMS &&
  sha256sum --check --strict --ignore-missing SHA256SUMS
```

Continue only if the signature verifies **and the exact archive you chose reports OK**. The command skips other files listed in the manifest. The same check covers the optional PKGBUILD. For later versions use the corresponding tag and filenames. The signature authenticates the manifest submitted by the project's release workflow. The binaries are built separately. If verification fails, stop. Check that the tag, signature bundle, manifest and archive all belong to the same release.

Extract **only the verified archive**. Choose the matching pair of commands in the directory containing the download.

**Arch bundle**

```bash
tar -xzf xmg-neo-e20-control-center-0.6.5-arch-x86_64.tar.gz &&
  cd xmg-neo-e20-control-center-0.6.5-arch-x86_64
```

**Source archive**

```bash
tar -xzf xmg-neo-e20-control-center-0.6.5-source.tar.gz &&
  cd xmg-neo-e20-control-center-0.6.5
```

Keep the original source directory or its verified archive. The source uninstaller checks the file list for that version.

## Requirements

Use a regular local account on x86_64 Linux with systemd, sudo and polkit. KDE Plasma 6 on Wayland is the reference desktop. PowerDevil provides screen brightness control. Linux profile sync needs a Power Profiles service on D-Bus. NVIDIA monitoring needs NVML from the NVIDIA driver.

* **Arch bundle.** The installer needs Bash, Python 3.11+, pacman, pkexec and bsdtar (libarchive). Pacman resolves application dependencies including WebKitGTK 4.1, GTK 3, libayatana-appindicator, curl, xdg-utils and Cosign.
* **Driver.** Install DKMS, build tools and matching headers for each installed kernel. Examples include `base-devel`, `dkms`, `linux-cachyos-headers` and `linux-cachyos-lts-headers` on CachyOS. Use `linux-headers` for the standard Arch kernel. Clang-built kernels also need clang, llvm and lld.
* **Source.** Use a writable system installation, recent stable Rust and Cargo, C and C++17 compilers, make, pkg-config, CMake 3.18+, GTK 3 and WebKitGTK 4.1 development files, libayatana-appindicator3, Qt and LayerShellQt 6.6+, OpenGL, Wayland and xkbcommon. Install Bash, Python 3.11+, curl, Cosign 3, xdg-utils, Node.js 22+, dbus-daemon, desktop-file-utils and xmllint. Cargo needs a network connection or a populated cache. Other distributions have not been tested.

For the driver, run `uname -r` and check that `/lib/modules/$(uname -r)/build/.config` exists for that kernel. A readable configuration file alone does not guarantee a successful build. If you have just replaced your kernel and its headers, reboot into the matching kernel before installing. [Arch and CachyOS package commands](README.md#installation-options)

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

For this release the first two report 0.6.5 and the third reports 0.3.1. The DKMS package version follows the app, while the kernel module has its own version. If the third command fails, check `dkms status`, `modinfo xmg_e20` and the kernel log for build or signing errors.

## Upgrading

For a pacman installation, open **Settings → General → Updates**. When a newer signed release is available, choose **Install update** and confirm the version. Approve the system authentication prompt. The app checks the archive digest and asks pacman to update only the installed XMG packages. It removes its temporary files after completion, cancellation or failure. Wait for any fan trial and recovery to finish before starting. Check the result before restarting the computer.

For a manual upgrade, choose **Quit** in the tray first. Closing the window normally leaves the app running.

For a pacman installation, verify the new bundle as above. Check which packages you have with `pacman -Q xmg-neo-e20-control-center` and `pacman -Q xmg-e20-dkms`. The second package is optional. From the extracted bundle, use the example matching your installation. These filenames apply to 0.6.5-2.

**App only**, including installations that already have module 0.3.1 from package 0.6.1-1.

```sh
sha256sum --strict -c packages.sha256 &&
  sudo pacman -U ./xmg-neo-e20-control-center-0.6.5-2-x86_64.pkg.tar.zst
```

**App and existing driver**, in one transaction.

```sh
sha256sum --strict -c packages.sha256 &&
  sudo pacman -U ./xmg-neo-e20-control-center-0.6.5-2-x86_64.pkg.tar.zst ./xmg-e20-dkms-0.6.5-2-x86_64.pkg.tar.zst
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

From the source archive, `./install.sh --build` builds and runs tests without installing. On Arch, `packaging/package.sh` builds the single-file installer and its checksum, both archives, PKGBUILD and SHA256SUMS in `dist/0.6.5-2/`. Use a baseline Arch x86-64 build environment. On an optimized host, `XMG_CRT_DIR` can point to a directory containing the generic Arch glibc Scrt1.o. The packaging script checks the KDE indicator's ISA requirement.
