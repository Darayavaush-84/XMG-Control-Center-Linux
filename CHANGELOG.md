## XMG Control Center for Linux 0.7.5

### Keyboard backlight

* Restore saved keyboard lighting before the graphical login screen on the XMG NEO E20.
* Respect the existing AC and battery lighting preferences independently.
* Restore the saved colour, effect and brightness while preserving an intentional switch-off.
* Fix keyboard initialization after a cold boot on the ITE 8291 controller.
* Fix a misleading command confirmation error when manually turning the keyboard back on after a controller reset.
* Avoid duplicate keyboard restoration at KDE login.
* Preserve the firmware idle timeout on battery and existing wake restoration behaviour.
* App-only installations continue to restore keyboard lighting at login.

### Installation and updates

* Version the Control Center and E20 driver packages independently. App updates skip an up-to-date driver and avoid unnecessary DKMS rebuilds.
* Show the current update step in a compact dialog with a spinner in all eight supported languages.
* The one-line and single-file installers now automatically stop running Control Center and KDE profile indicator services before upgrading.
* Previously active services restart automatically after a successful upgrade when the loaded driver is compatible.
* Upgrades are blocked during active fan curve tests or recovery.
* Running services remain untouched when packages are already up to date.
* The installer now indicates when a reboot is required to load an updated driver.
* Restore previously active services if the upgrade is cancelled before any XMG packages are changed.

### Security and packaging

* Update Rust dependencies to address four published RustSec advisories.
* Add automated security checks for Rust dependencies and the Arch Linux build environment before packaging.

### Other improvements

* Update all eight translations.
* Update installation instructions, upgrade documentation and the user guide.
* No kernel module changes. The experimental E20 driver remains at version 0.4.0.

### Upgrade notes

For the revised 0.7.5 release, use the latest one-line command or download the new signed `xmg-0.7.5.run` if you have both packages installed. Earlier updaters expect matching package versions or see 0.7.5 as current. The app package is now `0.7.5-2`. The driver package stays at `0.7.5-1`. For an app-only installation, follow the [manual upgrade instructions](https://github.com/Darayavaush-84/XMG-Control-Center-Linux/blob/main/INSTALL.md#upgrading).

After upgrading, launch the updated Control Center once before rebooting to migrate your existing keyboard lighting preferences. If the installer automatically restarts Control Center, this happens automatically.

Pre-login keyboard restoration has been tested on the XMG NEO 15 E20 with both AC and battery power.

## XMG Control Center for Linux 0.7.0

* On battery, the physical profile button now turns off workload switching and shows the manual change in KDE. The window and tray follow the same setting.
* Linux profile sync follows confirmed XMG changes on AC and battery. Selecting Overboost requests Performance. Balanced and Enthusiast request Balanced. A later manual Linux selection takes priority.
* Select an XMG mode on battery with the experimental E20 module 0.4.0. Automatic workload switching on battery is a separate option, off by default. CPU and GPU power limits remain under firmware and platform control.
* Restore a previously lit keyboard when activity resumes in KDE, including at the lock screen. The idle timeout and intentional switch-off remain available.
* Setup checks package versions separately, verifies the exact DKMS build and module on disk for every supported kernel and attempts to repair missing builds. Reboot after a driver upgrade. The app updater preserves app-only installations.
* Updated all eight languages. KDE idle detection requires KF6 IdleTime.

## XMG Hardware Diagnostic Tool 1.0 for Linux

* Follow numbered instructions in English with automatic countdowns. The tool shows profile changes when it can read them and asks for visual confirmation otherwise. It checks which settings returned to their starting values and summarises completed, skipped and inconclusive tests. Technical details stay in the report.
* Choose Basic, Advanced or Extended. Advanced is the default. Each report includes the diagnostic version and selected mode.
* Inspect USB and HID capabilities, look for ACPI methods and compare hardware observations with the tested E20. Extended adds longer monitoring and an optional suspend and resume test.
* Setup verifies the latest signed diagnostic script independently of Control Center releases. Verified bundles can use their included copy offline.
* Review the local report before sharing. Nothing is uploaded automatically. A detailed report helps me assess a laptop but cannot guarantee support.

## XMG Control Center for Linux 0.6.5

Changes since 0.6.3

* The KDE overlay now shows when a manual profile change disables automatic switching. The window and tray stay in sync. Turn automatic switching back on in either place to resume with your saved rules. Both notices are available in all eight languages.
* Install or update the app and experimental E20 driver with one command on Arch Linux and CachyOS. Setup selects kernel headers, verifies the signed release and checks DKMS.
* Install from a local bundle or a single `.run` file without downloading the release again.
* On pacman installations, choose **Install update** to verify and install newer releases with administrator approval. Only installed XMG packages are updated. Temporary files are removed afterwards.
* Run guided hardware diagnostics on other laptops without installing the E20 driver. The local ZIP includes a filtered ACPI timeline and compares notifications before, during and after each test. You choose whether to share it.
* Fixed a case where the ITE 8291 keyboard stayed dark after a short suspend. A manual switch-off still takes priority.
* EC diagnostics now show the last rejected keyboard lighting report.

The E20 kernel module remains at 0.3.1. No settings migration is required.

## XMG Control Center for Linux 0.6.3

First public release for the XMG NEO 15 (E20) on KDE Plasma Wayland.

* Switch XMG profiles from the tray or the laptop button. See the confirmed hardware mode on screen and optionally sync the Linux power profile.
* Let sustained CPU and GPU load choose a profile on AC power. Manual changes take priority.
* Save personal profiles with CPU limits, display brightness, keyboard lighting and the front light bar.
* Monitor temperatures and fan speeds, compare factory curves and test a shared five-point Balanced curve for 30 seconds.
* Check GitHub for updates in any of eight languages. The app verifies the Sigstore signature before offering a download and checks SHA-256 before saving it.

Includes the experimental xmg_e20 0.3.1 DKMS driver for the GMxMPxW board with BIOS N.1.06 and EC 1.18.

Arch Linux and CachyOS packages, source code, PKGBUILD and signed checksums are attached.
