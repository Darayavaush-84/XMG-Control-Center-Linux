# XMG Control Center 0.7.5 user guide

[Install or remove](INSTALL.md) · [Hardware compatibility](README.md#tested-hardware) · [Driver reference](driver/README.md) · [KDE indicator](osd/README.md) · [Release notes](CHANGELOG.md)

This guide covers the XMG NEO 15 (E20) on KDE Plasma Wayland. Run the app as your regular user. Dedicated E20 helpers handle privileged requests. Version 0.7.5 ships with experimental kernel module 0.4.0 and can use compatible functions of 0.2.0, 0.2.1, 0.3.0 and 0.3.1.

## Getting started

Open **XMG Control Center** from the Plasma application menu or run `xmg-control-center`. Opening the window leaves the current profiles unchanged. At sign-in, the tray starts first. The app creates its window when you open it. Starting the app again brings the existing window to the front.

* **Close the window** to keep enabled automation and update checks in the tray. Window graphs and their regular sensor reads pause.
* **Open** in the tray brings the window back. **Quit** stops the desktop app. The separate KDE profile indicator and the driver's keyboard timer can continue.
* In **System Settings → Autostart**, the tray, login restoration and profile indicator have separate entries. `xmg-control-center --tray` starts the tray without opening a new window.

Jump to a page with `xmg-control-center --page performance`. Use the English names below.

| Page | What to do there | Arguments for `--page` |
| --- | --- | --- |
| [Overview](#overview-and-monitoring) | Check the current mode, temperatures, fan speeds and screen brightness | `overview` |
| [Performance](#hardware-profiles) | Choose modes, manage automatic switching and cap CPU frequency | `performance`, `profiles`, `turbo` |
| [Cooling](#cooling) | Compare factory tables and test a temporary curve | `cooling`, `editor`, `curves` |
| [Lighting](#lighting) | Adjust the keyboard and front light bar separately | `lighting`, `bar` |
| [Power](#linux-power-and-battery) | Select a Linux profile and check battery health | `energy`, `battery`, `diagnostics` |
| [System](#controller-diagnostics) | Inspect hardware, storage, network and controller readings | `system`, `ec` |
| [Settings](#preferences-and-updates) | Choose a language and theme, check releases or configure startup | `settings`, `language`, `startup` |

## Preferences and updates

**Settings → General** offers dark, light and system themes. Under **Settings → Language**, choose a language or follow the desktop. Regional variants use the base language. Unmatched preferences fall back to English. The app and tray change immediately without changing KDE. XMG mode names stay the same in all eight languages.

The settings directory is `$XDG_CONFIG_HOME/xmg-control-center`, normally `~/.config/xmg-control-center`. The theme and language live in `interface.json`.

### Check for a release

**Settings → General → Updates** checks the [latest stable release](https://github.com/Darayavaush-84/XMG-Control-Center-Linux/releases/latest). Automatic checks start enabled. The first check is due one minute after startup, then every 24 hours, including in the tray. If the network is unavailable, the app retries after an hour. It rechecks an outstanding offer on the next launch. Turn off **Automatic checks** to use **Check now** only.

Before offering a newer release, the app verifies the signed checksum manifest against the release workflow and exact tag. Automatic checks never start an installation.

On a pacman installation, select **Install update**, confirm the version and approve the administrator prompt. A small dialog shows the current step in your language. The app verifies the archive and updates installed XMG packages independently. It skips an up-to-date driver and removes its temporary files. Wait for fan trials to finish first. After an app-only update, quit Control Center from the tray and reopen it. The KDE indicator restarts at your next login. After a driver update, check DKMS and reboot. If DKMS reports a problem, [check the driver](INSTALL.md#verify-the-installation) before restarting.

Source downloads and manual archive downloads still go to `~/Downloads`. The app leaves existing files alone. See [manual upgrades](INSTALL.md#upgrading).

## Hardware profiles

In **Performance**, select a hardware mode. The Overview shows the active mode and the reason for the last confirmed change. The tray also offers XMG and Linux modes, workload switching, personal profiles and a keyboard lighting switch.

| XMG mode | Sustained CPU limit (PL1) | Short CPU limit (PL2) | Profile indicator light on the test unit |
| --- | ---: | ---: | --- |
| Balanced | 35 W | 60 W | Off |
| Enthusiast | 55 W | 80 W | Half lit |
| Overboost | 120 W | 120 W | Fully lit |

These limits apply on AC power. Actual consumption varies with demand. The physical button works with the window closed. On Plasma Wayland, a two-second overlay shows the confirmed mode in the top left. Preview it without changing modes with `xmg-profile-osd --preview Balanced`. See [how the indicator detects changes](osd/README.md).

On battery, manual selection from the window, tray or a personal profile requires module 0.4.0 and its matching helpers. The app and driver require the observed 50/50 W CPU limits, automatic fans and stable power. Balanced and Overboost have both reported this pair. Only direct controller readings identify the mode. A different or unavailable limit blocks software switching. Firmware and GPU power limits still apply. On the tested E20, the tray switched from Overboost to Enthusiast on battery. With workload switching enabled for battery use, the laptop returned to Balanced after about 63 seconds of low activity.

All software changes require automatic fans, local access, a writable controller and consistent profile and limit readings. Without the module, the tested laptop may display a read-only estimate. The authorized local user can select a mode through the restricted helper and polkit. The app leaves the BIOS and voltages untouched.

### Automatic workload switching

**Adjust the XMG profile to the workload on battery too** is off by default. It requires the main workload switch and the 0.4.0 module. Enable both to use the same rules on battery. This can shorten runtime. Keeping the battery option off still lets the app detect button changes and yield to a manual choice. The app discards earlier load samples and restoration targets when the power source changes.

In **Performance**, turn on **Adjust the XMG profile to the workload**. It starts off on a new installation. Upgrades keep your previous choice. The app uses sensor readings without looking at running programs. Use **Manage** to adjust the thresholds and timing or restore defaults. Saving rules does not change the switch.

| Transition | Default conditions | Duration |
| --- | --- | ---: |
| Balanced → Enthusiast | At least 20% CPU use, a busy thread or sustained graphics demand | 6 s |
| Balanced → Overboost | At least 65% CPU use or the high-frequency CPU condition below | 12 s |
| Enthusiast → Overboost | Same CPU conditions as the direct transition | 8 s |
| Overboost → Enthusiast | CPU below 35% with continuing activity | 40 s |
| Either higher mode → Balanced | CPU below 12%, no sustained GPU demand and no saturated thread | 60 s |

The first sample sets a baseline. The observation interval is about two seconds plus read latency. Timers measure valid workload intervals and exclude command latency. The app waits through the first 90 seconds of boot and any login power restoration. After resume it needs fresh readings. A failed attempt starts a cooldown of at least 60 seconds before another rise.

<details>
<summary>How the CPU and GPU thresholds work</summary>

* A rapid CPU load increase can go straight to Overboost. One dip of up to 2.5 seconds is allowed during the rise. At least three quarters of the requested duration must be under high load, with a final valid high reading.
* The high-frequency CPU condition needs at least 52% CPU use, the busiest logical CPU at 80% or more of its ceiling and CPU power of at least 35 W. For custom rules, the minimum use is the larger of 80% of the high threshold rounded up and the Overboost exit threshold plus five percentage points. The normal high CPU threshold still works without clock or power measurements.
* A thread at 85% use or higher with high frequency and at least 20 W CPU power can request Enthusiast.
* GPU demand needs two consistent readings before time accumulates. By default, GPU use must reach 65% and power at least half the effective limit in the same reading. At 90% of the power limit, the utilization threshold drops by 15 percentage points.
* A missing GPU reading or a gap over 4.5 seconds resets the graphics timer. Demand can hold Enthusiast after four seconds. Entering it requires the configured rise time. New GPU activity near the end of an idle period can delay a drop while the app checks it. GPU load alone never requests Overboost.
* A missing CPU utilization reading restarts observation. Temperatures and throttling counters are diagnostic. Workload switching uses load, frequency and power. The laptop's thermal protection and the driver's fan trial checks operate independently.

</details>

A manual XMG or Linux selection takes priority. If the running workload monitor detects an external XMG change, the window and tray turn off automatic switching. The KDE overlay shows the new mode and explains why automatic switching stopped. Further button presses show only the selected mode. Another program can cause the same external change.

To resume, enable **Adjust the XMG profile to the workload** in Performance or the tray. The overlay confirms your choice and the monitor starts with fresh samples using your saved thresholds and delays. The current mode stays in effect until a rule calls for a change.

From 0.3.0 the module checks the starting mode just before issuing a command. The physical button can still intervene between the final read and the write.

When you disable switching or choose **Quit**, the app tries to restore the initial mode only while it still controls the current selection and all prerequisites hold. If it loses track of the mode, it leaves the current choice alone. A preference save failure and an unconfirmed restore are reported separately.

### Personal profiles

Under **Performance → Personal profiles**, create, duplicate, edit or delete up to 24 profiles. Use a unique name of up to 40 characters. Choose the XMG and Linux profiles, CPU ceiling, screen brightness, keyboard level and light bar state. **Skip** leaves an item untouched. Save the profile, then choose **Apply**.

Only an explicit XMG or Linux selection takes over power management. An explicit Linux choice overrides XMG sync. Applying a profile leaves login settings alone. The app checks prerequisites before starting. If a step fails, it stops and lists completed, unchanged and pending steps. Completed changes remain active. A newer screen brightness adjustment takes precedence.

The editor keeps an unfinished draft if another session changes the profile list. Check the selection before saving again. Profiles use stable IDs in `profiles.json`. Workload rules live in `gaming.json`. Older settings migrate on the first explicit edit. The earlier `--page gaming` shortcut still opens Performance.

## Overview and monitoring

**Overview** refreshes CPU and GPU temperatures and graphs every two seconds. It keeps up to 60 seconds of readings in memory. A dash means a reading is unavailable. The moving average covers up to five seconds of valid samples. A fallback sensor may provide only an instantaneous reading.

The CPU thermal sampler runs separately about every 150 ms. **Performance** and **System** show instantaneous values, peaks, thermal events and the time spent throttling in the observed window. CPU package power comes from differences in the energy counter. After a pause or reset it needs two fresh valid readings.

NVIDIA monitoring uses NVML only when the GPU is already active. The app omits readings when the library is missing, power state is uncertain or the GPU is suspended. A power-limit flag alone cannot establish high demand. **System** shows the Dynamic Boost capability reported by the NVIDIA driver. Use `xmg-control-center --diagnose` to check for a startup error reported by `nvidia-powerd`.

With the window open, the app waits two seconds between controller reads. From driver 0.3.0, each sample combines the profile, RPM readings, trial state and latest release outcome. A change during collection invalidates the sample. With older modules the app compares the state before and after separate reads. Overview temperatures come from system sensors. Hidden windows pause polling while enabled workload switching retains only the readings it needs.

Drag **Screen brightness** or use the arrow keys. PowerDevil changes the internal panel between 5% and 100%. With login restoration enabled, the app records the final confirmed value even if an intermediate request failed. Settings remain in effect after closing the window.

## Linux power and battery

**Power → Linux profiles** applies a manual Linux selection immediately. Two optional rules use the Power Profiles D-Bus service and the [KDE indicator](osd/README.md).

* **Sync with XMG** follows the next confirmed hardware change on AC or battery, including a button press. Balanced and Enthusiast select Linux Balanced. Overboost selects Performance.
* **Switch the Linux profile when the power source changes** lets you select AC and battery policies. Save the rule. The indicator waits for a stable transition lasting 2.5 seconds, even after quitting the app. At sign-in the rule applies only with Linux profile restoration enabled. A later XMG sync can supersede it.

**Battery** shows charge, capacity, reported health, estimates and electrical readings in [Linux power supply units](https://docs.kernel.org/power/power_supply_class.html). Estimates depend on workload and disappear when flow is zero or data is inconsistent. The ≈ symbol marks power calculated from voltage and current.

**Battery details** compares Linux and controller capacities. The physical meaning of CYCN has not been verified on this laptop. The N.1.06 ACPI table can substitute design capacity for full charge capacity below a CYCN value of 50. Any charge threshold exposed by the system is read-only.

## Lighting

The built-in laptop illustration uses [E20 product photos](https://www.xmg.gg/en/news-xmg-neo-m20/) as a reference and works offline. Overview reflects detected lighting. **Lighting** previews keyboard and chassis changes independently before you apply them. Colours and animations are approximate. Unapplied changes stay in the window. The app ignores older previews on disk.

### RGB keyboard

The tested ITE 8291 reports its effect and level but cannot read back a solid colour. With direct HID control, turning the keyboard off sets brightness to zero and preserves the effect. Turning it on applies your chosen level. If the controller still reports its reset state, the app also applies your saved colour or effect when keyboard restoration is enabled. At zero, the app suggests the last positive level observed in the session, then the saved keyboard level, then 25 out of 50. If another program shut down the controller, apply a colour or effect to reinitialize it.

**Keep keyboard backlight on** prevents idle timeout on AC power with automatic fans. If the light is already off, press a key and turn it on. You can still turn it off manually. This option starts disabled, requires administrator approval and applies system-wide even after closing the app or rebooting. On battery the firmware timer applies. If the driver suspends this feature after an error, turn it off and check the driver before enabling it again.

With module 0.3.0, 0.3.1 or 0.4.0 the app can pause the driver's timer checks after a confirmed manual switch-off, without changing your preference. Turning the light back on resumes checks. The driver forgets this hint on resume. It may miss changes made by other tools.

**Restore backlight on battery** is a separate option for the ITE keyboard with module 0.3.0, 0.3.1 or 0.4.0. It starts disabled. With the app open or in the tray, it can restore a previously lit keyboard after unplugging AC or waking on battery. It leaves an already lit keyboard alone and respects a confirmed switch-off from the app, tray or a personal profile. When AC returns or the laptop wakes on AC, restoration depends on the keep-awake option.

Keep the app running in the tray for wake restoration. The app remembers the last positive brightness and any known colour or effect for this session. If the controller retains its mode and drops the level to zero, the app restores brightness alone. If the ITE 8291 revision 0003 returns the specific dark startup report observed after sleep, the app can also restore the last known style. With no known style it requests brightness alone.

The startup report `88 00 05 05 XX 08 01 00` accepts a brightness byte from `00` to `32` in hexadecimal (0 to 50). All seven other bytes must match. A positive level prevents automatic wake restoration. Level zero still requires a previously lit keyboard and the relevant power option. The boot service also recognizes the exact cold-start report `88 00 05 F0 24 08 01 00` on its first read. The level in this report does not establish that the LEDs are lit. No report with control byte zero can confirm a write.

At session start the device can confirm RGB mode and brightness, but it cannot report the actual colour. The app can reuse a saved colour only when keyboard restoration is enabled, the setting was on, and both the mode and positive brightness match. A saved preference by itself cannot switch on a dark keyboard during wake restoration.

After one minute of inactivity the KDE indicator asks the running app to check whether the keyboard is lit. When activity resumes, the app checks again, including at the lock screen. If the level dropped to zero, it can restore a previously observed positive level. This uses **Restore backlight on battery** when unplugged and **Keep keyboard backlight on** on AC. The app reads no keystrokes. For an idle return it waits up to ten seconds for device access. Keep the indicator running and use the app to turn the light off intentionally. Changes from unrelated tools may be indistinguishable from a timeout.

In one battery test on the E20, the keyboard went dark after about ten minutes without sleep. Pressing Shift at the lock screen restored brightness to 50/50 within about four seconds. In a separate test the keyboard stayed dark after a deliberate switch-off from the tray.

The app waits up to 90 seconds after detecting a wake or power change for USB access to return. It checks power and the keyboard report again before sending a command. It never repeats a write after losing confirmation. The battery option also controls whether a saved keyboard preset can run before login on battery.

### Front light bar

The light bar switch acts immediately on AC with automatic fans. Applying a fixed colour or rainbow sequence requires administrator approval. Each channel accepts 0 to 36. Use the switch to turn the bar off. RGB effects are experimental and unavailable in incompatible controller modes. Login restoration supports only the bar's on/off state.

### Keyboard access

The udev rule `/usr/lib/udev/rules.d/70-xmg-control-center-rgb.rules` covers the lighting interface of USB device `048d:6004`, revision `0003`, interface `01`, protocol `00`. Applications in the active local session gain access to this device.

The app runs isolated Python 3 code to communicate over hidraw. It checks the HID report descriptor fingerprint and requires a unique controller with a recognized response. It shares an exclusive lock with XMG Backlight. The controller confirms mode and level. Check the visible colour on the keyboard itself. See the [Linux hidraw documentation](https://docs.kernel.org/hid/hidraw.html).

## Cooling

**Cooling** shows the current mode, both fan speeds and temperatures. Only a 0.2.x module reporting a previous temporary boost can show **Return to auto**. Modules from 0.3.0 onward cannot force fan boost. Overboost selects a power profile.

### Edit and test a curve

The editor controls one shared curve. Drag the points, use the buttons or adjust the points with the keyboard. The five percentages are requests at the controller's first five positive steps. Firmware controls both fans using both thermal inputs.

| Preset | T1 | T2 | T3 | T4 | T5 |
| --- | ---: | ---: | ---: | ---: | ---: |
| Silent | 30 | 30 | 36 | 45 | 60 |
| Basic | 30 | 30 | 40 | 50 | 60 |
| Medium | 30 | 33 | 44 | 55 | 60 |
| Enhanced | 35 | 40 | 50 | 60 | 65 |

Levels cannot decrease from left to right. At each step the minimum is Silent and the maximum is 65%. The editor starts with your saved curve or Enhanced. Saving writes just the five levels to `fan-profile.json`. Undoing edits reloads the saved selection. If another session changes the file, the editor keeps your draft and asks you to reload.

The graph compares CPU and GPU factory requests separately. Even Medium may request less cooling than automatic control. Step zero does not guarantee that the fans stop.

1. Check EC readiness in the editor. This check is read-only.
2. On AC, select Balanced with automatic fans. The driver checks the firmware family and variant, both sensors, AC power and 35/60 W limits. The CPU must be below 75 °C and the GPU below 68 °C.
3. Choose **Apply for 30 s**, confirm and authenticate. The status bar shows time remaining and the requested levels. The physical button may stop changing profiles during the trial.
4. Choose **Restore** to end early or let the driver restore automatic control. Verify that restoration succeeded before issuing other controller commands.

> [!WARNING]
> The timeout is nominal. A persistent communication failure can leave the trial active for longer. Avoid heavy workloads and other controller commands during recovery. If automatic control cannot be confirmed, reboot.

The timer runs in the driver independently of the window. The driver also attempts restoration on power loss, changed conditions, suspend and module exit. From module 0.2.1 the editor reports the last stop reason and recovery attempts. Saving a curve never applies it automatically. See [fan trial safeguards](driver/README.md#balanced-fan-curve-trial).

### Factory curves

The factory view compares three families and three profiles on EC 1.18. Selecting a table changes the graphs only. Blue shows rising thresholds and orange shows falling thresholds on the internal 0 to 200 scale. The blue band marks two CPU steps that can yield the same request. With the GPU at step zero, the second fan may behave differently. Thresholds do not guarantee RPM. A sample marker appears only for the detected table with a valid temperature.

## Controller diagnostics

**System → EC diagnostics** takes one sample when opened. Choose **Read EC again** for another. Reads happen sequentially and can reflect different instants. The controller filters temperature readings, so they can differ from general system sensors.

The GPU path can reuse the previous reading or substitute 32 after ten invalid responses. When uncertain, the app shows a raw value, counter `069D` and bit `GC6I` instead of a temperature in °C. A value of 32 alone does not trigger a warning. A zero in both `gpu_misses` and `gpu_skip` cannot prove freshness. Controller requests remain visible even when the temperature is uncertain.

A possible EC constraint means the aggregate code and two secondary limits match a firmware table entry. This is one input to the CPU limit calculation. The EC's PL1 and PL2 fields are separate. An inactive secondary constraint does not rule out other limits. CPU and GPU codes are status values. If reads disagree, the app shows both raw values.

With module 0.3.1 or 0.4.0, the diagnostics page and `xmg-control-center --diagnose` include WMI operation counts, errors, mean and peak transaction time, wait time and fan recovery attempts. Reading these in-memory statistics adds no WMI traffic.

If the ITE keyboard returns an unrecognised lighting report, the same page and `--diagnose` show the last rejected eight bytes in hexadecimal. The label distinguishes an initial reading from a write confirmation. A rejected reading cannot trigger a lighting command. An invalid confirmation does not trigger a retry.

The app keeps only the last such report in the private session file `$XDG_RUNTIME_DIR/xmg-ite-rejected.json` when available. It contains the lighting response and the stage of the operation. It contains no keystrokes or device identifiers. A later successful reading leaves this diagnostic available for troubleshooting. Read-only checks do not replace the session file.

### Optional trace

The diagnostic command includes thermal data and a battery comparison when available. To request 12 read-only samples and save them in a new file, run the following in a writable directory.

```sh
xmg-control-center --trace-ec 12 > e20-readings.csv
```

Choose 1 to 60 attempts. The command waits three seconds between the end of one attempt and the start of the next. Standard output contains the header and successful rows, separated into fields by semicolons. Failures go to standard error and cause a nonzero exit status. The app creates no automatic log file.

* `start_ms` and `end_ms` are relative to command startup. `uptime_ms` counts from boot.
* Linux CPU limits in microwatts are blank when unreadable or changing. EC limits are raw values usually comparable with watts in steady state.
* Fields ending in `_hex` are hexadecimal. `cpu_code_hex` and `gpu_code_hex` describe the second thermal path. `limit_code_hex` aggregates several sources. `cap1` and `cap2` are candidate values. In the observed firmware path, zeros in both mean no limit from this source.

The driver pauses extended sampling during temporary fan control or recovery. Offline results need confirmation on the laptop.

## Turbo Boost and startup

Open **Performance → Turbo Boost** or run `xmg-control-center --page turbo`. New installations start with restoration disabled.

**Apply limit** sets the frequency ceiling on all 16 logical CPUs of the i7-10875H with Intel P-State active. Choices are 4.0, 4.2, 4.5, 4.7, 4.9 and 5.1 GHz. The last restores the original maximum. Turbo stays enabled. Actual clocks depend on workload and processor limits. The app waits up to one second and confirms the ceiling twice across all logical CPUs. If a change fails, it attempts to roll back outstanding changes and rechecks the previous values.

To remember the ceiling for your session, enable login restoration in **Settings → Startup and login**, select the Turbo Boost limit and save. Subsequent confirmed **Apply limit** changes update the saved value.

### Before login

Set a system-wide hardware profile, CPU limit or both. Choose **Save startup** and authenticate. The setting applies from the next boot. The CPU limit also applies on battery. The hardware profile requires AC power. To remove the rule, choose **Skip** for both settings and **Disable startup**. Current values remain unchanged.

The `xmg-e20-boot.service` unit reads `/etc/xmg-e20-boot.conf` before login. It applies the CPU limit first and can wait up to 90 seconds for consistent controller and power readings. You can sign in during that wait, so a change can occur after Plasma starts. It keeps an existing non-Balanced mode at initialization and respects a CPU ceiling different from both the original and requested one. The service exits after the attempt. Inspect its log with `journalctl -b -u xmg-e20-boot.service`.

A system setting takes priority over its matching KDE restore entry until you select **Skip**. Screen, light bar and Linux power settings belong to the session. XMG sync can still change the Linux profile in response to a hardware change.

### Keyboard lighting before login

With the E20 driver installed, enable **Restore settings** and **RGB keyboard** under **Settings → Startup and login**, then save. In **Lighting**, select the power sources you want.

| Power at startup | Required option |
| --- | --- |
| AC adapter | Keep keyboard backlight on |
| Battery | Restore backlight on battery |

Only the registered account can save this system-wide preset. At the next graphical boot, `xmg-e20-keyboard.service` checks the power source and the driver before the login screen. With the relevant option off, lighting stays under firmware control. An explicit off setting remains off when restoration is enabled. The battery idle timer still applies. KDE does not replay the preset, even if the device was unavailable at boot. An app-only installation without the E20 driver retains keyboard restoration at login.

After an upgrade, start the updated app once before rebooting or run `xmg-control-center --sync-keyboard-boot` from the authorized desktop session. This publishes existing settings without changing the current lighting. The service reads only a validated preset in `/etc/xmg-e20-keyboard-boot.conf` and the system account registration. It waits up to 1.5 seconds for device discovery and has a four-second startup timeout independent of CPU and profile restoration. Inspect the result with `journalctl -b -u xmg-e20-keyboard.service`. To stop restoring the keyboard, clear **RGB keyboard** and save.

## Restore settings at login

In **Settings → Startup and login**, enable **Restore settings**, select the keyboard, light bar, display, XMG profile, Linux profile or CPU ceiling individually and save. With the E20 driver, the keyboard selection applies before login as described above. The first save records current values. Confirmed app commands update selected items. Save again to capture external changes such as a button press. Previews and temporary fan commands are excluded.

The keyboard can report effects but cannot read back a solid colour. To save an existing colour, select it and choose **Apply colour** after enabling restoration. The last confirmed style and positive level are stored separately from the off state. Login restoration on battery skips the light bar and XMG profile.

Plasma runs `/etc/xdg/autostart/xmg-control-center-restore.desktop` once without a window. With no enabled preference it issues no commands. Preferences live in `login.json`. The following switches have different effects.

| Command | Effect |
| --- | --- |
| `xmg-control-center --check-restore` | Show the KDE session plan without changing settings. |
| `xmg-control-center --save-session` | Enable restoration of current values while keeping the Turbo Boost preference. |
| `xmg-control-center --restore-session` | Apply saved KDE session selections. |

The app checks the screen immediately, then retries only pending items for up to 90 seconds. When restoring both profiles, it waits for the hardware mode and CPU limits to agree. Editing saved preferences stops an active restore. A new Linux profile during the wait or a non-Balanced hardware mode after initialization leaves the profile choices untouched.

During the first 90 seconds after boot, a protocol error on AC with 45/135 W limits can indicate controller initialization. Those limits identify no mode. XMG commands wait for valid readings. A persistent error appears as unavailable. Waiting changes no power limits or fan speeds.

## Advanced tools

* **System → Hardware** offers a reboot into firmware settings when login1 supports it. Save work before confirming. The app rechecks availability and respects system inhibitors.
* `./install.sh --build` builds and tests the project without installing it. A read-only `--screenshot /path/to/image.png` run saves an image and exits. It uses real machine readings. Review the image before sharing.
* The Tauri window embeds `ui/` assets. `src/app/commands.rs` validates requests and `src/app/telemetry.rs` collects readings. Browser tests stay outside the executable. Run `node tests/browser.cjs` and `node tests/browser-failures.cjs` with Playwright available and `CHROMIUM` set to the browser executable if needed.
