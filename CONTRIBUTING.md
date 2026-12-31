# Contributing to XMG Control Center for Linux

Bug reports, translations, documentation fixes and pull requests are welcome. The maintainer can test hardware changes on the [NEO 15 (E20)](README.md#tested-hardware). Support for other models depends on contributors with access to those machines.

## Report a problem

[Check existing issues](https://github.com/Darayavaush-84/XMG-Control-Center-Linux/issues) first. If you open a new issue, include the following.

* What you tried, what you expected and what happened. For intermittent behaviour, include how often it happened and how long you tested.
* Laptop model and generation, CPU, GPU, distribution, kernel and desktop session. Mention AC or battery power and whether another hardware manager is running.
* Installation method, app and loaded module versions. Include only relevant lines from the checks below. If a command fails, include its error.

```bash
uname -r
cat /sys/class/dmi/id/{sys_vendor,product_name,board_vendor,board_name,bios_version,ec_firmware_release}
xmg-control-center --version
xmg-profile-osd --version
cat /sys/module/xmg_e20/version
xmg-control-center --diagnose
```

Review output and screenshots before sharing them. Remove serial numbers, account names, network identifiers, private paths and unrelated logs. If a fan trial cannot confirm restoration, stop issuing commands and reboot. Do not repeat the trial to collect logs.

## Propose hardware support

A shared chassis or USB ID is a starting point. For a different model, describe the board and firmware, the interface you have identified, what you verified on the device and what remains unknown. Starting with read-only observations makes it easier to review the mapping.

For a hardware change, document how the driver identifies the supported device, rejects incompatible ones and handles interrupted communication. Include tests for failure paths and distinguish simulated results from physical validation. Do not relax the existing E20 checks to try commands on another model.

## Test your changes

From a checkout with the [source dependencies](INSTALL.md#requirements), build and run the test suites as a normal user.

```sh
./install.sh --build
```

This does not install the application. For a focused check, choose the relevant suite.

| Area | Command or guide |
| --- | --- |
| Driver and helpers | `python3 -B -m unittest discover -s driver` |
| Installer, after building | `python3 -B -m unittest discover -s packaging` |
| Benchmarks, offline | `python3 -B -m unittest discover -s benchmarks` |
| KDE profile indicator | [Build and test](osd/README.md#build-and-test) |
| Translation catalogs | [Adding a language](locales/README.md) |

## Submit a pull request

Fork the repository and keep each change focused. Explain the problem, the user-visible effect, how you tested it and any remaining limitations. Include screenshots for visible changes. Keep local measurements, generated packages and machine-specific files out of the commit.

See [NOTICE](NOTICE) for the licensing terms of each component.

## Updating Linux diagnostics

Keep the tool version in `diagnose.py` independent of the desktop version. Bump `VERSION` when the diagnostic behaviour changes and run `python3 -B -m unittest discover -s packaging -p test_diagnostics.py`. A push changing the script on `main` runs the fixture tests and signs the source revision and SHA-256. The workflow publishes a single `latest` file on `diagnostic-manifest`. No app build, release asset change or tag is required. Check the workflow result and run the diagnostic command in the README. A failed workflow leaves the previous signed version available.
