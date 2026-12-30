# XMG Control Center for Linux

Press the profile button on your **XMG NEO 15 (E20)** while a game is running. Plasma shows the mode the laptop actually switched to. The tray follows along, and Linux can change its power profile with it.

[Download the latest release](https://github.com/Darayavaush-84/XMG-Control-Center-Linux/releases/latest) · [Check compatibility and install](INSTALL.md) · [Release notes](CHANGELOG.md) · [Guida in italiano](GUIDE.it.md)

![XMG Control Center on Linux showing Enthusiast mode, CPU and GPU temperatures, fan speeds and keyboard lighting](docs/images/overview.png)

*The English interface with example readings. The benchmark results below come from the physical laptop.*

## One button, two sets of power settings

The three modes you know from the Windows Control Center live in the laptop. On Linux you can select them from the app or the tray, or keep using the button next to the power switch. A separate KDE indicator reads the controller and shows the new mode for two seconds, even after you quit the app.

Enable **Sync with XMG** to have Linux follow the next hardware change. The two Balanced entries below are intentional. Enthusiast raises the laptop's power limits while keeping the desktop on its balanced policy.

| XMG mode | CPU limits on the test unit (PL1 / PL2) | Linux profile with sync enabled |
| :--- | :--- | :--- |
| Balanced | 35 / 60 W | Balanced |
| Enthusiast | 55 / 80 W | Balanced |
| Overboost | 120 / 120 W | Performance |

These are limits on AC power. Live CPU package power is shown separately.

| Performance | Power management |
| :---: | :---: |
| ![XMG profiles and automatic switching](docs/images/performance.png) | ![Linux power profiles and XMG sync](docs/images/energy.png) |

## Why a busy GPU selects Enthusiast

A game can keep the GPU busy while most CPU cores sit idle. With automatic switching enabled, six seconds of sustained graphics demand can take the laptop from Balanced to Enthusiast. Only CPU demand can request Overboost. After a minute of low activity, the default rules return to Balanced.

Here's why. In the graphics test on our RTX 2070 SUPER, Enthusiast and Overboost delivered almost identical frame rates. Adding work on six CPU threads gave Overboost a measurable lead.

| 1080p workload | Balanced | Enthusiast | Overboost |
| :--- | ---: | ---: | ---: |
| GPU rendering | 176.40 fps | 197.54 fps | 197.46 fps |
| Rendering + CPU simulation | 59.09 fps | 65.57 fps | 68.20 fps |

Median of three runs per mode in the [long synthetic tests](https://github.com/Darayavaush-84/XMG-Control-Center-Linux/tree/v0.6.3/benchmarks), with app 0.6.0 and driver 0.3.0. Linux stayed on Performance with automatic fans. These figures compare fixed hardware modes on one Linux machine. Individual games will vary.

The mixed test still fell below the default CPU threshold. For workloads like that, you can choose Overboost yourself. **A manual change takes priority**, including one detected from the laptop button. Automatic switching is off by default, runs in the tray on AC with automatic fans and uses sensor readings without looking up running games.

## Set up the laptop for the way you use it

| Keyboard and front light bar | Cooling |
| :---: | :---: |
| ![Keyboard colours, effects and separate chassis lighting controls](docs/images/lighting.png) | ![Temporary five-point fan curve editor](docs/images/editor.png) |

* **Lighting.** Pick a solid keyboard colour or an effect, adjust brightness and control the front light bar separately. Restore your preferred lighting at sign-in.
* **Personal profiles.** Save up to 24 combinations of XMG mode, Linux power policy, CPU frequency cap, display brightness and lighting. Leave any setting unchanged.
* **Cooling.** Compare factory curves and watch both fan speeds. The experimental editor tests five points on one shared Balanced curve for 30 seconds. Independent fan curves are unavailable on this firmware. Controller errors can delay restoration.
* **Diagnostics.** Check thermal throttling, power limits and controller response times. NVIDIA monitoring skips a sleeping GPU.

## Tested hardware

| | Test system |
| :--- | :--- |
| Laptop | XMG NEO 15 (E20), XNE15E20 |
| Board and firmware | NB02 GMxMPxW · BIOS N.1.06 · EC 1.18 · project 15 |
| CPU and memory | Intel Core i7-10875H, 8 cores / 16 threads · 32 GB RAM |
| Graphics | Intel UHD Graphics and NVIDIA GeForce RTX 2070 SUPER Mobile · NVIDIA 620.85.02 |
| RGB keyboard | ITE 8291 · USB 048d:6004 · revision 0003 |
| Desktop | CachyOS x86_64 · Linux 7.4.0-6-cachyos · KDE Plasma 6.8.4 on Wayland |

The [experimental driver](driver/README.md) was also built for 6.18.68-1-cachyos-lts. We expect similar configurations of the **same E20** with different RAM or storage to work if the board, firmware and controller checks match. Other GPUs, firmware versions and NEO generations are untested. The module refuses mismatched hardware. [Check your machine before installing](INSTALL.md).

## Languages and updates

English · Italiano · Deutsch · Français · Español · Polski · Svenska · Norsk bokmål

The window and tray follow your desktop language. You can change both immediately in Settings.

[Settings → General → Updates](docs/images/settings.png) checks GitHub for stable releases once a day. You can disable automatic checks or check manually. The app verifies the signed checksums against this repository's release workflow and the exact version tag. Choose an Arch bundle or source archive to download. The file appears in `~/Downloads` only after its SHA-256 matches. Installation stays in your hands.

[Installation and verification](INSTALL.md) · [Italian manual](GUIDE.it.md) · [KDE indicator](osd/README.md) · [Third-party notices](THIRD_PARTY.txt)

Independent community project, unaffiliated with XMG or Schenker Technologies. The application uses [GPL-3.0-only](LICENSE), the kernel driver [GPL-2.0-only](LICENSES/GPL-2.0-only.txt) and the documentation [CC BY-SA 4.0](LICENSES/CC-BY-SA-4.0.txt). See [NOTICE](NOTICE) for artwork and font terms.
