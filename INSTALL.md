# Installing XMG Control Center 0.7.5

[Quick start](README.md#installation) · [First install](#first-install) · [Upgrade](#upgrading) · [Remove](#removal) · [Personal settings](#personal-settings)

Keep using the same packaging method for updates and removal.

| Method | First install | Upgrade | Removal |
| --- | --- | --- | --- |
| Arch Linux or CachyOS | Automatic setup or the verified bundle | Automatic setup for both packages, or `pacman -U` | `pacman -R` |
| Build from the project source archive | `install.sh` builds locally | Remove the old version first | Matching source installer with `--remove` |

The commands below assume Bash. Start with `bash` if your login shell is Fish. Use a regular account with sudo access. Never launch the GUI or the installer as root.

## Automatic installation

The [one-line installer](README.md#installation) authenticates the versioned setup script before running it. It downloads the latest stable Arch bundle and checks the signed manifest and the archive digest. Run it as your regular user. It supports a first installation of both packages or an upgrade when both are already installed through pacman. For an app-only or source installation, follow the manual instructions below.

If you have already verified and extracted the Arch bundle, run `bash setup.sh --local` in that directory. Use `bash setup.sh --check` to preview compatibility without installing anything.

Setup compares installed app and driver packages separately. It upgrades only older packages and refuses downgrades. For each supported kernel, it checks the DKMS registration and the module version on disk. If a build is missing, setup attempts to repair it and checks again. Verify the results before rebooting. The running kernel keeps the old module until reboot.

### Verify the setup script before running it

Use Bash, curl, GNU coreutils and Cosign 3 from trusted packages. On an up-to-date Arch Linux or CachyOS system, install any missing tools with `sudo pacman -S --needed bash curl coreutils cosign`. Use the following command as a regular user. It downloads the [0.7.5 setup script](https://github.com/Darayavaush-84/XMG-Control-Center-Linux/releases/download/v0.7.5/setup.sh) and its [signature](https://github.com/Darayavaush-84/XMG-Control-Center-Linux/releases/download/v0.7.5/setup.sh.sigstore.json) into a temporary directory. It checks the SHA-256 pinned in the command and verifies the exact GitHub Actions identity with Cosign **before starting Bash on the downloaded file**. A failed check ends the command. Do not pipe a downloaded script into a shell.

```bash
bash -c 'set -eu; d=$(mktemp -d /tmp/xmg.XXXXXXXX); trap "rm -f $d/setup.sh $d/setup.sh.sigstore.json; rmdir $d" EXIT; r=https://github.com/Darayavaush-84/XMG-Control-Center-Linux; for f in setup.sh setup.sh.sigstore.json; do curl -qfsSL --proto =https --proto-redir =https "$r/releases/download/v0.7.5/$f" -o "$d/$f"; done; echo "d8df16f5865614566eb6d1bd690782eaa1de25af3f88e5755e91e945b6190836  $d/setup.sh" | sha256sum -c -; cosign verify-blob --bundle "$d/setup.sh.sigstore.json" --certificate-identity "$r/.github/workflows/installers.yml@refs/heads/main" --certificate-oidc-issuer https://token.actions.githubusercontent.com "$d/setup.sh"; bash "$d/setup.sh" "$@"' xmg
```

For a compatibility preview, append ` --check` to the command. Setup then reads the hardware and kernel information without installing packages. The command still needs a connection for the initial download. To use diagnostics, append ` --diagnose`. Setup selects the latest stable release when installing and verifies its archive before extracting it.

## Single-file installer

Download [xmg-0.7.5.run](https://github.com/Darayavaush-84/XMG-Control-Center-Linux/releases/download/v0.7.5/xmg-0.7.5.run) and [its signature](https://github.com/Darayavaush-84/XMG-Control-Center-Linux/releases/download/v0.7.5/xmg-0.7.5.run.sigstore.json) together. In their directory, run the following command as a regular user with Cosign 3 installed. Bash starts the installer only after the signature and the version line both pass.

```bash
cosign verify-blob --bundle xmg-0.7.5.run.sigstore.json \
  --certificate-identity 'https://github.com/Darayavaush-84/XMG-Control-Center-Linux/.github/workflows/installers.yml@refs/heads/main' \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com xmg-0.7.5.run &&
  head -n 2 xmg-0.7.5.run | grep -Fxq '# XMG Control Center 0.7.5. Run this file from a trusted source as a regular user.' &&
  bash ./xmg-0.7.5.run
```

Cosign checks the complete installer, including its shell header and embedded archive. The installer also checks the archive and both package hashes. The separate `.run.sha256` file detects transfer errors. Add `--check` or `--diagnose` to the final Bash command for a preview or diagnostics. Save pending edits before upgrading. Pacman may download missing dependencies.

For offline use, verify the files while connected and keep the verified copy in a trusted directory. If you move the files to another computer, verify them again there with a trusted Sigstore root. Never run the installer after a failed verification.

### Build record

For the build details, download [BUILD-PROVENANCE.json](https://github.com/Darayavaush-84/XMG-Control-Center-Linux/releases/download/v0.7.5/BUILD-PROVENANCE.json) and [its signature](https://github.com/Darayavaush-84/XMG-Control-Center-Linux/releases/download/v0.7.5/BUILD-PROVENANCE.json.sigstore.json). Use the Cosign command below to check the record without executing any downloaded file. The record lists the tag commit, packaging commit, pinned Arch image, build run and SHA-256 digests. The release tag identifies the application and driver. The distribution archive includes the packaging revision and its updated installation instructions.

```bash
cosign verify-blob --bundle BUILD-PROVENANCE.json.sigstore.json \
  --certificate-identity 'https://github.com/Darayavaush-84/XMG-Control-Center-Linux/.github/workflows/installers.yml@refs/heads/main' \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com BUILD-PROVENANCE.json
```

## Hardware diagnostics

**XMG Hardware Diagnostic Tool 1.0** runs on Linux with Python 3.11 or newer. It does not require the Control Center or the E20 module. With curl, Bash, coreutils and Cosign 3 available, run the following command as a regular user in a writable directory.

```bash
bash -c 'set -eu; d=$(mktemp -d /tmp/xmg.XXXXXXXX); trap "rm -f $d/setup.sh $d/setup.sh.sigstore.json; rmdir $d" EXIT; r=https://github.com/Darayavaush-84/XMG-Control-Center-Linux; for f in setup.sh setup.sh.sigstore.json; do curl -qfsSL --proto =https --proto-redir =https "$r/releases/download/v0.7.5/$f" -o "$d/$f"; done; echo "d8df16f5865614566eb6d1bd690782eaa1de25af3f88e5755e91e945b6190836  $d/setup.sh" | sha256sum -c -; cosign verify-blob --bundle "$d/setup.sh.sigstore.json" --certificate-identity "$r/.github/workflows/installers.yml@refs/heads/main" --certificate-oidc-issuer https://token.actions.githubusercontent.com "$d/setup.sh"; bash "$d/setup.sh" "$@"' xmg --diagnose
```

The command verifies the setup script first. Setup uses Cosign to verify the diagnostic manifest signed by the repository’s diagnostics workflow on `main`. It downloads `diagnose.py` from the exact signed commit, checks its SHA-256 and removes the temporary download when the tool exits. If the network is unavailable, an installer with a verified local bundle can use its included copy. A bad signature or checksum stops the online run. The current Arch bundle and single-file installer include Diagnostic Tool 1.0 for offline use. Older downloads keep their original copy. In the source archive, run the included file directly with `python3 -IB diagnose.py` for offline use.

From a trusted checkout, use `python3 -IB diagnose.py` to run the local file. Use `--version` to check the tool version, `--mode basic`, `--mode advanced` or `--mode extended` to skip the first menu, or `--inventory-only` for an unattended Basic report without sudo or a browser. Use `--output DIRECTORY` to choose an existing parent directory.

| Mode | What it collects | Typical time budget |
| --- | --- | --- |
| Basic | Board and firmware versions, CPU and GPU identifiers, WMI and ACPI inventory, available sensors, battery, lighting and power limits. | About 30 seconds |
| Advanced (default) | Basic plus USB endpoints, declared ITE HID reports, ACPI method candidates, readings and optional guided tests. | 5 to 10 minutes |
| Extended | Advanced plus optional monitoring at idle and after profile changes, and a manual suspend and resume test. | 15 to 30 minutes |

Times are estimates. You can skip any step. For restricted ACPI tables the tool asks before using sudo for bounded reads of DSDT and SSDT files. It checks table headers and checksums, then looks for selected method declarations in memory. It never evaluates firmware code or saves raw tables. This limited scan can miss methods and can return false positives. A matching name, notification or controller ID cannot establish driver compatibility.

### Guided tests

Start with the charger connected and note your settings. Save your work before testing sleep. Skip the battery test if the battery is low or unreliable. The tool never triggers sleep or changes settings itself.

1. Leave the laptop idle for the five-second countdown. This step ends automatically.
2. If you recognise the performance button, press it **once**, then press **Enter** to confirm. Take as much time as you need. The tool checks the profile after you confirm. If it cannot verify a change, answer the question on screen without pressing the button again. Follow the prompts for up to three presses in total, stopping when the starting profile returns.
3. For each remaining control, follow the numbered instruction, type the number that matches what you observed and press Enter. Manual steps have no time limit. Type `S` and press Enter to skip a test or `Q` and Enter to finish and save.
4. Restore your settings manually. Check the final summary for settings that still differ or could not be verified and for completed, skipped and inconclusive tests.

The report compares ACPI notifications before, during and after each action. A visual observation is recorded separately from sensor readings.

Extended monitoring offers 2, 5 or 10 minutes per window. Press Enter to end a window early. The tool records available fan speeds, temperatures, frequencies, battery readings and power limits, plus estimated average power when energy counters are readable. It generates no load. Times in the ACPI timeline include time asleep. Active sensor times exclude it. Linux `genl` and ACPI multicast access are needed for notifications. Missing readings do not prove a feature is absent.

The final menu lets you view the summary, open a public GitHub issue form or exit. Each report identifies the tool version and mode. The local ZIP contains three files.

* `summary.txt` summarises the hardware, comparisons and guided observations.
* `report.json` contains structured readings, user observations and any monitoring windows.
* `acpi-events.json` holds up to 4,096 filtered notifications and a count of excess events.

The tool omits system UUIDs, serial numbers, network addresses, log files and typed text. WMI GUIDs identify interfaces. Hardware combinations and firmware hashes can still distinguish configurations. Review the files before attaching the ZIP manually to a public issue. No report is uploaded automatically. A detailed report helps me assess compatibility without guaranteeing support.

## Check the laptop first

The optional **experimental** xmg_e20 0.4.0 module talks directly to the embedded controller. A driver fault can hang the machine. Do not run another controller manager alongside it. Check these values before installing the driver.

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

The [Arch quick start](README.md#installation) downloads and verifies the bundle automatically. For a manual download, install Cosign 3 and GNU coreutils from a trusted source. On an up-to-date Arch system use `sudo pacman -S --needed cosign coreutils`. From the [0.7.5 release](https://github.com/Darayavaush-84/XMG-Control-Center-Linux/releases/tag/v0.7.5) download **SHA256SUMS**, **SHA256SUMS.sigstore.json** and one project archive into a new, empty folder.

* **Arch Linux or CachyOS** uses `xmg-neo-e20-control-center-0.7.5-arch-x86_64.tar.gz`.
* **Building from source** uses `xmg-neo-e20-control-center-0.7.5-source.tar.gz`. GitHub's automatic source snapshots have different checksums.

Run both checks from that folder before extracting anything.

```sh
cosign verify-blob --bundle SHA256SUMS.sigstore.json \
  --certificate-identity 'https://github.com/Darayavaush-84/XMG-Control-Center-Linux/.github/workflows/release.yml@refs/tags/v0.7.5' \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com SHA256SUMS &&
  sha256sum --check --strict --ignore-missing SHA256SUMS
```

Continue only if the signature verifies **and the exact archive you chose reports OK**. The command skips other files listed in the manifest. The same check covers the optional PKGBUILD. For later versions use the corresponding tag and filenames. The signature authenticates the manifest submitted by the project's release workflow. The binaries are built separately. If verification fails, stop. Check that the tag, signature bundle, manifest and archive all belong to the same release.

Extract **only the verified archive**. Choose the matching pair of commands in the directory containing the download.

**Arch bundle**

```bash
tar -xzf xmg-neo-e20-control-center-0.7.5-arch-x86_64.tar.gz &&
  cd xmg-neo-e20-control-center-0.7.5-arch-x86_64
```

**Source archive**

```bash
tar -xzf xmg-neo-e20-control-center-0.7.5-source.tar.gz &&
  cd xmg-neo-e20-control-center-0.7.5
```

Keep the original source directory or its verified archive. The source uninstaller checks the file list for that version.

## Requirements

Use a regular local account on x86_64 Linux with systemd, sudo and polkit. KDE Plasma 6 on Wayland is the reference desktop. PowerDevil provides screen brightness control. Linux profile sync needs a Power Profiles service on D-Bus. NVIDIA monitoring needs NVML from the NVIDIA driver.

* **Arch bundle.** The installer needs Bash, Python 3.11+, pacman, pkexec and bsdtar (libarchive). Pacman resolves application dependencies including WebKitGTK 4.1, GTK 3, libayatana-appindicator, curl, xdg-utils and Cosign.
* **Driver.** Install DKMS, build tools and matching headers for each installed kernel. Examples include `base-devel`, `dkms`, `linux-cachyos-headers` and `linux-cachyos-lts-headers` on CachyOS. Use `linux-headers` for the standard Arch kernel. Clang-built kernels also need clang, llvm and lld.
* **Source.** Use a writable system installation, recent stable Rust and Cargo, C and C++17 compilers, make, pkg-config, CMake 3.18+, GTK 3 and WebKitGTK 4.1 development files, libayatana-appindicator3, Qt and LayerShellQt 6.6+, KF6 IdleTime (Arch package `kidletime`), OpenGL, Wayland and xkbcommon. Install Bash, Python 3.11+, curl, Cosign 3, xdg-utils, Node.js 22+, dbus-daemon, desktop-file-utils and xmllint. Cargo needs a network connection or a populated cache. Other distributions have not been tested.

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

The app adds desktop entries in `/etc/xdg/autostart`. The optional driver installs its module sources under `/usr/src/xmg-e20-0.4.0` and loads at boot. The source installer records its files in `/var/lib/xmg-control-center/installed.json`.

### Verify the installation

Check `dkms status` before rebooting with the driver. If a build failed, inspect the build log under `/var/lib/dkms/xmg-e20/0.4.0` and correct the kernel headers. Pacman may already have registered the package. A failed source install can retain module sources if DKMS cleanup fails. After resolving the DKMS error, retry `./install.sh --remove` from the same source folder.

Reboot after installation. Run `xmg-control-center --diagnose`, then open **XMG Control Center** from Plasma. The tray and indicator start at sign-in. Workload switching and restoring personal settings are opt-in.

With the driver installed, compare the app version, indicator version and **loaded module** after reboot.

```sh
xmg-control-center --version
xmg-profile-osd --version
cat /sys/module/xmg_e20/version
```

For this release the first two report 0.7.5 and the third reports 0.4.0. The app package is `0.7.5-2`, the DKMS package is `0.7.5-1` and the kernel module is `0.4.0`. These versions change independently. If the third command fails, check `dkms status`, `modinfo xmg_e20` and the kernel log for build or signing errors.

## Upgrading

**Moving to the revised 0.7.5 release**. If you have both packages installed, use the current one-line command or download the new signed [single-file installer](#single-file-installer). The original 0.7.5 app sees the same tag as current. Older updaters expect the app and driver package versions to match. For an app-only installation, use the manual app command below.

For a complete Arch or CachyOS installation, rerun the one-line command or use the signed single-file installer. Save pending edits first. Setup checks the fan trial state and stops the running XMG tray and profile indicator through the current user’s KDE services just before replacing packages. Close any manually started instance if prompted. Setup restarts only the services it stopped once DKMS checks pass and a compatible module is loaded. Reboot after verification to load a newer module. If the loaded version is missing or incompatible, the services stay stopped until the next login. Setup leaves the services alone when both packages are current.

For a pacman installation, open **Settings → General → Updates**. When a newer signed release is available, choose **Install update** and confirm the version. Approve the system authentication prompt. The progress dialog shows the current step in your selected language. The app checks the archive digest and asks pacman to upgrade only outdated, installed XMG packages. An up-to-date driver stays installed without a DKMS rebuild. It checks the exact module on disk and the DKMS registration for each kernel. If that check fails, use the matching single-file installer to repair the build before rebooting. It removes its temporary files after completion, cancellation or failure. Wait for any fan trial and recovery to finish before starting. Check the result before restarting the computer.

For a manual upgrade, choose **Quit** in the tray first. Closing the window normally leaves the app running.

For a pacman installation, verify the new bundle as above. Check which packages you have with `pacman -Q xmg-neo-e20-control-center` and `pacman -Q xmg-e20-dkms`. The second package is optional. From the extracted bundle, use the example matching your installation. These filenames apply to the revised 0.7.5 bundle. Check for newer local packages first to avoid a downgrade.

**App only**. This preserves an app-only setup. To enable battery profile commands on an earlier installation with the driver, upgrade both packages and reboot.

```sh
sha256sum --strict -c packages.sha256 &&
  sudo pacman -U --needed ./xmg-neo-e20-control-center-0.7.5-2-x86_64.pkg.tar.zst
```

**App and existing driver**, in one transaction. `--needed` skips each package already at the target version.

```sh
sha256sum --strict -c packages.sha256 &&
  sudo pacman -U --needed ./xmg-neo-e20-control-center-0.7.5-2-x86_64.pkg.tar.zst ./xmg-e20-dkms-0.7.5-1-x86_64.pkg.tar.zst
```

Sign out and back in to restart the KDE indicator. If you updated the driver, check DKMS and reboot. The AUR package named `xmg-control-center` targets a different laptop. Check the origin of any existing installation before migrating.

For a source installation, remove the previous version with its own installer first. Personal preferences remain in your home directory.

Before downgrading to 0.6.x, turn off workload switching on battery to remove the optional `battery` field from `gaming.json`.

### Keyboard preset after upgrading

With the E20 driver, launch the updated app once before the next reboot or run `xmg-control-center --sync-keyboard-boot` as the registered user in the active desktop session. This saves the selected keyboard preset for the [next graphical startup](GUIDE.md#keyboard-lighting-before-login). Check the AC and battery options in **Lighting**.

## Removal

### Before you uninstall

1. Connect AC power. Turn off workload switching and end any trial with **Restore**. Confirm automatic fan control has resumed before choosing **Balanced**. If recovery is still pending, avoid further controller commands and reboot.
2. Clear **RGB keyboard** under **Settings → Startup and login** and save. If the GUI is unavailable, quit the app and run `pkexec /usr/lib/xmg-control-center/e20-keyboard disable` in the registered desktop session. Check that `/etc/xmg-e20-keyboard-boot.conf` is absent.
3. If enabled, turn off **Lighting → Keep keyboard backlight on** and disable **Before login** settings under **Settings → Startup and login**. Do this before removing the helpers. If the GUI is unavailable, the equivalent commands are `sudo /usr/lib/xmg-control-center/e20-advanced keyboard:off` for the keyboard and `sudo /usr/lib/xmg-control-center/e20-boot disable` for system startup. Use only the commands for features you enabled.
4. Choose **Quit** from the tray. Closing the window can leave the app running.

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

From the source archive, `./install.sh --build` builds locally and runs tests without installing. To create release packages on Linux x86_64, use `bash packaging/package.sh` as a regular user with Docker access, Bash, GNU tar, coreutils and Python. The script starts a disposable Arch container pinned by digest. It does not mount host directories. After pacman and Cargo fetch the dependencies, it disconnects the network and runs the build and tests as an unprivileged user. The container is removed at exit. Installation does not require Docker.

The build uses `packaging/PKGBUILD.in` for the app and `packaging/PKGBUILD-dkms.in` for the driver. Keep the driver version and revision unchanged for app-only updates. Bump the driver package when its files or dependencies change. Outputs go to `dist/0.7.5-2/`. For a separate local test run use `XMG_DIST_DIR=/path/to/output bash packaging/package.sh`. Local outputs have checksums. Only the release workflows issue the project signatures.

### Dependency checks

Run `bash packaging/package.sh --audit-only` to check dependencies in a disposable Arch container without building or signing an installer. This works even if the output directory already contains a signed release. The [dependency workflow](https://github.com/Darayavaush-84/XMG-Control-Center-Linux/actions/workflows/dependencies.yml) runs on pushes to `main`, pull requests and manual requests. The installer build checks its own container before switching off networking. New release tags also run the checks before signing checksums.

* `cargo audit --deny warnings` checks the entire lockfile against [RustSec](https://rustsec.org/) and the crates.io index. Vulnerabilities and warnings, including withdrawn versions, stop the build. Update the affected packages and the Linux license inventory in `THIRD_PARTY.txt`, then rerun the tests.
* The [Arch Security Tracker](https://security.archlinux.org/) check uses the container's package versions. It stops on versions below a published fix or an exact match for a version marked vulnerable. Other matches without a listed fix appear in the log for review. Check those against upstream release notes before publication. This check covers the builder. Users still need to update their system libraries.

If a check fails to retrieve or read the advisory data, resolve the error and rerun it. The build does not upload the host's package list.

### Release verification

The manual [Build and sign installers workflow](https://github.com/Darayavaush-84/XMG-Control-Center-Linux/actions/workflows/installers.yml) runs on `main`. It checks the release tag against the application and driver sources, creates the packages in a disposable Arch container and verifies the archives. A separate job signs the complete installers and build record. Its identity is tied to `installers.yml@refs/heads/main`.

For publication, verify the signatures and match every file to the signed build record. Keep the three-entry `SHA256SUMS` format for existing clients. Sign that manifest with the release workflow at the corresponding tag and verify it before uploading. Publish the detached signatures alongside the exact files they cover. A local build or an unsigned checksum alone does not establish release authenticity.
