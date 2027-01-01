# XMG Control Center for Linux

[![Latest release](https://img.shields.io/github/v/release/Darayavaush-84/XMG-Control-Center-Linux)](https://github.com/Darayavaush-84/XMG-Control-Center-Linux/releases/latest)
[![Release asset downloads](https://img.shields.io/github/downloads/Darayavaush-84/XMG-Control-Center-Linux/total)](https://github.com/Darayavaush-84/XMG-Control-Center-Linux/releases)
[![App license](https://img.shields.io/badge/app-GPLv3-blue)](LICENSE)
[![Kernel module license](https://img.shields.io/badge/driver-GPLv2-blue)](LICENSES/GPL-2.0-only.txt)

Press the profile button on your **XMG NEO 15 (E20)** during a game. Plasma shows the mode the laptop actually switched to. The tray follows along, and Linux can change its power profile with it.

This open-source desktop app brings hardware profiles, cooling, lighting and power settings together on Linux. It includes an optional experimental kernel driver for the E20.

**[Download](https://github.com/Darayavaush-84/XMG-Control-Center-Linux/releases/latest)** · <a href="#tested-hardware">Compatibility</a> · <a href="#installation">Install</a> · <a href="#updating">Update</a> · <a href="#uninstallation">Uninstall</a> · <a href="#screenshots">Screenshots</a> · <a href="#faq">FAQ</a> · [User guide](GUIDE.md) · [Changelog](CHANGELOG.md)

## Installation

**Arch Linux and CachyOS · x86_64**

Use Bash, curl, GNU coreutils and Cosign 3 from trusted packages. On an up-to-date Arch Linux or CachyOS system, install any missing tools with `sudo pacman -S --needed bash curl coreutils cosign`. Then run this command as your regular user to install or update the app and experimental E20 driver. It checks the setup script and its signature before execution.

```bash
bash -c 'set -eu; d=$(mktemp -d /tmp/xmg.XXXXXXXX); trap "rm -f $d/setup.sh $d/setup.sh.sigstore.json; rmdir $d" EXIT; r=https://github.com/Darayavaush-84/XMG-Control-Center-Linux; for f in setup.sh setup.sh.sigstore.json; do curl -qfsSL --proto =https --proto-redir =https "$r/releases/download/v0.7.5/$f" -o "$d/$f"; done; echo "d8df16f5865614566eb6d1bd690782eaa1de25af3f88e5755e91e945b6190836  $d/setup.sh" | sha256sum -c -; cosign verify-blob --bundle "$d/setup.sh.sigstore.json" --certificate-identity "$r/.github/workflows/installers.yml@refs/heads/main" --certificate-oidc-issuer https://token.actions.githubusercontent.com "$d/setup.sh"; bash "$d/setup.sh" "$@"' xmg
```

Setup checks the <a href="#tested-hardware">laptop and firmware</a> before installing the driver. If they do not match, you can run [hardware diagnostics](INSTALL.md#hardware-diagnostics) instead. On a supported E20, review the package list and enter your password when prompted. Reboot if setup reports that a new module needs to be loaded.

The [verified installer](INSTALL.md#verify-the-setup-script-before-running-it) checks the signed manifest and archive before extraction. Append ` --check` for a preview. For the app alone, see [manual installation](INSTALL.md#verify-the-download).

![Overview in English with the Enthusiast profile, CPU and GPU temperatures, fan speeds and keyboard lighting](docs/images/overview.png)

*Screenshots use example readings. The benchmark results below come from the physical laptop.*

## Key features

| What you can do | On the tested E20 |
| :--- | :--- |
| Switch XMG modes from the app, tray or laptop button | Balanced, Enthusiast and Overboost with a KDE on-screen indicator |
| Let the workload choose a mode | Adjustable CPU and GPU thresholds, timing and manual override |
| Match Linux power settings to the laptop | Optional XMG sync and separate rules for AC and battery |
| Save personal profiles | Up to 24 combinations of power settings, CPU frequency cap, display brightness and lighting |
| Control lighting | [Restore the keyboard before login](GUIDE.md#keyboard-lighting-before-login) on AC or battery. Adjust colours, effects and brightness and control the front light bar separately. |
| Monitor the hardware | Temperatures, fan speeds, thermal throttling, power limits and controller response times |
| Compare and test fan curves | **Experimental.** One shared five-point Balanced curve for 30 seconds. No independent fan curves. |
| Restore settings at login and check for updates | Select what to restore. The app verifies signed releases before offering downloads. |

## Tested hardware

> [!IMPORTANT]
> **Check the model and firmware before installing the driver.** Only the NEO 15 (E20) configuration below has been tested. The module refuses a different board or firmware. Do not run two managers for the same embedded controller (EC).

| Component | Test system |
| :--- | :--- |
| Laptop | XMG NEO 15 (E20), XNE15E20 |
| Board and firmware | NB02 GMxMPxW · BIOS N.1.06 · EC 1.18 · project 15 |
| CPU and memory | Intel Core i7-10875H, 8 cores / 16 threads · 32 GB RAM |
| Graphics | Intel UHD Graphics and NVIDIA GeForce RTX 2070 SUPER Mobile · NVIDIA 620.85.02 |
| RGB keyboard | ITE 8291 · USB 048d:6004 · revision 0003 |
| Desktop | CachyOS x86_64 · Linux 7.4.0-6-cachyos · KDE Plasma 6.8.4 on Wayland |

Run this read-only check. The four lines should match the values below.

```sh
cat /sys/class/dmi/id/{product_name,board_name,bios_version,ec_firmware_release}
```

```text
XMG NEO (CML/E20)
GMxMPxW
N.1.06
1.18
```

Other RAM or storage configurations of the same E20 should work if all [driver checks](INSTALL.md#check-the-laptop-first) pass. Other GPUs and generations are untested. The module also built for 6.18.68-1-cachyos-lts.

## Installation options

**Version 0.7.5** · [Single-file installer](https://github.com/Darayavaush-84/XMG-Control-Center-Linux/releases/download/v0.7.5/xmg-0.7.5.run) · [Installer signature](https://github.com/Darayavaush-84/XMG-Control-Center-Linux/releases/download/v0.7.5/xmg-0.7.5.run.sigstore.json) · [Installer SHA-256](https://github.com/Darayavaush-84/XMG-Control-Center-Linux/releases/download/v0.7.5/xmg-0.7.5.run.sha256) · [Arch bundle](https://github.com/Darayavaush-84/XMG-Control-Center-Linux/releases/download/v0.7.5/xmg-neo-e20-control-center-0.7.5-arch-x86_64.tar.gz) · [Source](https://github.com/Darayavaush-84/XMG-Control-Center-Linux/releases/download/v0.7.5/xmg-neo-e20-control-center-0.7.5-source.tar.gz) · [SHA256SUMS](https://github.com/Darayavaush-84/XMG-Control-Center-Linux/releases/download/v0.7.5/SHA256SUMS) · [Signature](https://github.com/Darayavaush-84/XMG-Control-Center-Linux/releases/download/v0.7.5/SHA256SUMS.sigstore.json)

The signed manifest covers both archives and PKGBUILD. The full installer and setup script have separate signatures. See [installer verification](INSTALL.md#single-file-installer) and the [signed build record](INSTALL.md#build-record).

Setup selects the kernel headers, installs dependencies and checks the driver build for each detected kernel. Use one controller manager at a time. Secure Boot may require [module signing](INSTALL.md#requirements).

* **Local installer**. [Check the signature before running the installer](INSTALL.md#single-file-installer). It includes both packages and the diagnostic tool.
* **Extracted Arch bundle**. After [verifying the archive](INSTALL.md#verify-the-download), run `bash setup.sh --local` in the extracted folder.
* **Other models**. Run the [Linux diagnostic tool](INSTALL.md#hardware-diagnostics) to help me assess your laptop. **I can’t guarantee support for models I don’t own.** See the <a href="#faq">FAQ</a> before sharing a report.

<details>
<summary><strong>Manual installation on Arch Linux and CachyOS</strong></summary>

The AUR package `xmg-control-center` targets a different laptop. The E20 package is `xmg-neo-e20-control-center`.

On an up-to-date system with `sudo`, run the commands below in **Bash** as your regular user. If you use Fish, start `bash` first.

```bash
sudo pacman -S --needed curl cosign coreutils tar gzip libarchive python polkit
```

For the **driver**, run only the line for each kernel you have installed. Check the running kernel with `uname -r`. [Other kernels and Secure Boot](INSTALL.md#requirements)

| Kernel | Driver prerequisites |
| :--- | :--- |
| Arch Linux | `sudo pacman -S --needed dkms base-devel linux-headers` |
| Arch Linux LTS | `sudo pacman -S --needed dkms base-devel linux-lts-headers` |
| CachyOS | `sudo pacman -S --needed dkms base-devel linux-cachyos-headers clang llvm lld` |
| CachyOS LTS | `sudo pacman -S --needed dkms base-devel linux-cachyos-lts-headers clang llvm lld` |

[Verify and extract the release archive](INSTALL.md#verify-the-download), then follow the [first installation instructions](INSTALL.md#first-install). Choose the app alone for desktop controls, available sensors and compatible ITE keyboard lighting. Hardware profiles, E20 fan readings and the light bar require the driver.

</details>

<details>
<summary><strong>Build from source on other distributions</strong></summary>

Only CachyOS has been tested. Check the [build requirements](INSTALL.md#requirements). Verify the [project source archive](INSTALL.md#verify-the-download), extract it and open its directory. Keep the matching sources for removal.

```bash
./install.sh --check --driver &&
  ./install.sh --driver
```

For the app alone, omit `--driver` from both commands. For a build and tests without installation, run `./install.sh --build`. Afterwards, [verify the installation](INSTALL.md#verify-the-installation).

</details>

## Updating

**Getting 0.7.5-3**. With both packages installed, use the updated [one-line command](#installation) or the new [signed installer](INSTALL.md#single-file-installer) for this upgrade. The original 0.7.5 app sees the same tag as current. Earlier updaters expect matching package versions. The driver package stays at `0.7.5-1`. For the app alone, use the [manual upgrade instructions](INSTALL.md#upgrading).

**Settings → General → Updates** checks GitHub daily, including while the app runs in the tray. You can turn automatic checks off or select **Check now**. The app verifies the signature against the exact release tag and workflow. For pacman installations, choose **Install update** and approve the administrator prompt. A small dialog shows the current step in your language. Installed packages are updated independently, so app updates skip an up-to-date driver and avoid a DKMS rebuild. After a driver upgrade, check DKMS and reboot to load the new module. The app checks the archive digest and removes temporary files afterwards. Manual downloads stay in `~/Downloads`.

* On **Arch or CachyOS** with both packages installed, save your edits, finish any fan tests and rerun the <a href="#installation">one-line installer</a>. It stops active XMG services in your KDE session before replacing packages and restarts them after verification if the loaded driver is compatible. For a manual upgrade or an app-only installation, [follow the pacman instructions](INSTALL.md#upgrading).
* To [migrate your keyboard lighting](GUIDE.md#keyboard-lighting-before-login), launch the updated app once before rebooting. An automatic tray restart does this for you.
* For a **source installation**, use the old version's installer to remove it before installing the new version. Your preferences stay in your home directory.

## Uninstallation

**Before removing anything**, turn off workload switching, return to automatic fans and Balanced on AC, clear **RGB keyboard** and save, then disable **Keep keyboard backlight on** and any **Before login** settings you enabled, then choose **Quit** in the tray. [Cleanup and recovery instructions](INSTALL.md#removal)

| Installation | Command |
| :--- | :--- |
| Arch or CachyOS, app and driver | `sudo pacman -R xmg-neo-e20-control-center xmg-e20-dkms` |
| Arch or CachyOS, app only | `sudo pacman -R xmg-neo-e20-control-center` |
| Arch or CachyOS, remove only the driver | `sudo pacman -R xmg-e20-dkms` |
| Source, from the matching source folder | `./install.sh --remove` |

After removing the native driver, check [the account file](INSTALL.md#removal). Reboot to unload the module. Personal settings are preserved unless you [remove them separately](INSTALL.md#personal-settings).

## Automatic profile switching

Enable **Performance → Adjust the XMG profile to the workload**. On AC with automatic fans, six seconds of sustained GPU demand can take the laptop from Balanced to Enthusiast. Only CPU demand can request Overboost. A minute of low activity returns it to Balanced with the default settings.

**A manual choice takes priority**, including one detected from the laptop button. The app watches sensor readings without looking up running games. Workload switching is off by default. Once enabled, it runs in the tray.

Turn on **Power → Linux profiles → Sync with XMG** to have Linux follow the next confirmed hardware change on AC or battery. The [KDE indicator](osd/README.md) shows the confirmed mode for two seconds even after you quit the app.

| XMG mode | CPU limits on AC (PL1 / PL2) | Linux profile with sync enabled |
| :--- | :--- | :--- |
| Balanced | 35 / 60 W | Balanced |
| Enthusiast | 55 / 80 W | Balanced |
| Overboost | 120 / 120 W | Performance |

On battery, the experimental E20 module 0.4.0 supports manual profile selection from the app and tray. **Adjust the XMG profile to the workload on battery too** is a separate option, off by default. A manual button press still turns off workload switching and shows a notice in KDE. On the tested E20, CPU limits remained at 50/50 W in all three modes on battery. Selecting Overboost does not override firmware limits.

## Performance benchmarks

| 1080p workload | Balanced | Enthusiast | Overboost |
| :--- | ---: | ---: | ---: |
| GPU rendering | 176.40 fps | 197.54 fps | 197.46 fps |
| Rendering + CPU simulation | 59.09 fps | 65.57 fps | 68.20 fps |

Enthusiast and Overboost were almost tied in the GPU test. The mixed workload benefited from manually selecting Overboost. Results are medians of three synthetic runs per fixed mode on the test laptop with app 0.6.0 and driver 0.3.0. [Method and limitations](https://github.com/Darayavaush-84/XMG-Control-Center-Linux/tree/main/benchmarks)

## Screenshots

| Performance | Power management |
| :---: | :---: |
| ![XMG profiles and automatic switching](docs/images/performance.png) | ![Linux power profiles and XMG sync](docs/images/energy.png) |
| **Keyboard and front light bar** | **Cooling** |
| ![Keyboard colours and separate chassis lighting controls](docs/images/lighting.png) | ![Temporary five-point fan curve editor](docs/images/editor.png) |

[View the update settings](docs/images/settings.png)

## Supported languages

English · Italian · German · French · Spanish · Polish · Swedish · Norwegian Bokmål

The window and tray follow your desktop language. You can change both immediately in Settings.

## FAQ

<details>
<summary>Will it work on another XMG, TUXEDO, Eluktronics or Tongfang laptop?</summary>

A shared chassis or keyboard alone does not establish compatibility. The [experimental driver](driver/README.md) checks the board, firmware, WMI interface and EC project. Keep those checks in place. The optional module is specific to the tested E20. You can run [guided diagnostics](INSTALL.md#hardware-diagnostics) without installing it.

</details>

<details>
<summary>What does the diagnostic tool do? Does sharing a report guarantee support?</summary>

The [Linux diagnostic tool](INSTALL.md#hardware-diagnostics) saves a local ZIP with hardware details, firmware versions and sensor readings. Optional guided tests record changes and ACPI notifications that Linux exposes when you press the profile button, adjust keyboard lighting or resume from sleep.

It doesn’t install drivers, change hardware settings, record keystrokes or upload anything automatically. Review the ZIP before attaching it to a public GitHub issue.

**Sharing a report doesn’t guarantee support.** Whether I can add support depends on what the report reveals, how complex the changes are and how much time I have. For models I don’t own, I may need your help testing changes.

</details>

<details>
<summary>What is the difference between Basic, Advanced and Extended diagnostics?</summary>

| Mode | When to choose it |
| --- | --- |
| **Basic** | Start here if you only have a moment. The automatic inventory identifies the hardware and firmware and lists available sensors. |
| **Advanced** (default) | Choose this for most support requests. It adds ACPI and USB/HID analysis and lets you show what changes when you press the profile button or adjust the lighting. |
| **Extended** | Choose this for cooling, power or wake issues. It adds longer monitoring and an optional suspend and resume test. |

The more detail you can provide, the easier it is for me to distinguish a repeatable response from an unrelated change. For example, a longer recording can reveal a delayed fan response that a single reading would miss. Every guided test is optional. Even an Extended report cannot guarantee support.

With Bash, curl, GNU coreutils and Cosign 3 installed, run the signed diagnostic tool on Linux without installing Control Center.

```bash
bash -c 'set -eu; d=$(mktemp -d /tmp/xmg.XXXXXXXX); trap "rm -f $d/setup.sh $d/setup.sh.sigstore.json; rmdir $d" EXIT; r=https://github.com/Darayavaush-84/XMG-Control-Center-Linux; for f in setup.sh setup.sh.sigstore.json; do curl -qfsSL --proto =https --proto-redir =https "$r/releases/download/v0.7.5/$f" -o "$d/$f"; done; echo "d8df16f5865614566eb6d1bd690782eaa1de25af3f88e5755e91e945b6190836  $d/setup.sh" | sha256sum -c -; cosign verify-blob --bundle "$d/setup.sh.sigstore.json" --certificate-identity "$r/.github/workflows/installers.yml@refs/heads/main" --certificate-oidc-issuer https://token.actions.githubusercontent.com "$d/setup.sh"; bash "$d/setup.sh" "$@"' xmg --diagnose
```

Press Enter for Advanced. The report includes the tool version and mode. Review it before sharing.

</details>

<details>
<summary>Do I need TUXEDO Control Center, tuxedo-drivers or XMG Backlight Installer?</summary>

The test laptop runs without all three. Avoid competing tools that write to the same keyboard or embedded controller. Check which tool owns the hardware before switching.

</details>

<details>
<summary>What about Ubuntu, Fedora and other desktops?</summary>

The [source build](INSTALL.md#requirements) targets x86_64 Linux with systemd. The project provides no DEB or RPM packages. The on-screen indicator targets KDE Plasma 6 on Wayland. Brightness and power controls depend on desktop services.

</details>

<details>
<summary>Does Secure Boot work? What happens after a kernel update?</summary>

Secure Boot may require your distribution's DKMS signing setup. The release signature covers the download. Your kernel decides which modules it can load. DKMS normally rebuilds the module when matching kernel headers are available. Check `dkms status` after updates.

</details>

<details>
<summary>Does it flash the firmware? How do I return to automatic cooling?</summary>

The driver does not flash BIOS or EC firmware. It sends commands to the running controller. Trials use a shared curve and can temporarily affect the profile button. Select **Restore** to end a trial early. If restoration cannot be confirmed, stop issuing commands and reboot. [Fan trial safeguards](driver/README.md#balanced-fan-curve-trial)

</details>

<details>
<summary>What keeps running when I close the window?</summary>

When the tray is available, closing the window leaves workload switching and update checks running if enabled. **Quit** stops the app. The separate KDE indicator can still show button changes and apply Linux power rules. The driver handles the keyboard idle timer.

</details>

## Contributing

Have a different model or a reproducible issue? [Read the contribution guide](https://github.com/Darayavaush-84/XMG-Control-Center-Linux/blob/main/CONTRIBUTING.md) before opening an issue or pull request. Hardware changes need evidence from the target machine.

## License and credits

Independent community project, unaffiliated with XMG or Schenker Technologies. [Application GPL-3.0-only](LICENSE) · [Kernel driver GPL-2.0-only](LICENSES/GPL-2.0-only.txt) · [Documentation CC BY-SA 4.0](LICENSES/CC-BY-SA-4.0.txt) · [Artwork and fonts](NOTICE) · [Third-party notices](THIRD_PARTY.txt) · [Release notes](CHANGELOG.md)
