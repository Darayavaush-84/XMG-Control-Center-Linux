# XMG E20 driver

**Experimental kernel module `xmg_e20`, version 0.4.0.** This driver supports the XMG NEO (CML/E20) with an NB02 GMxMPxW board, BIOS N.1.06, embedded controller (EC) firmware 1.18 and EC project ID 15. It binds to the validated BC WMI interface. A similar model name or firmware version is insufficient. Loading the module leaves the current hardware profile unchanged.

> **Use only one driver to manage the EC.** Two drivers can interfere with each other's commands. If a fan curve trial ends without confirmation that automatic control has resumed, stop issuing commands and reboot.

## Installation

Follow the [installation guide](https://github.com/Darayavaush-84/XMG-Control-Center-Linux/blob/main/INSTALL.md). Install matching headers for every kernel you use. The installer's `--driver` option builds the module for the running kernel before installation. DKMS rebuilds it when you update the kernel.

The installer configures `modules-load.d` to load the module at boot and `modprobe.d` to enable `controls=1`. For **sensor access only**, an administrator can put the following line in `/etc/modprobe.d/xmg-e20.conf` and reboot.

```text
options xmg_e20 controls=0
```

## Permissions

The root-owned file `/etc/xmg-e20.user` contains one line in the form `UID:username`. The registered user's active local session can ask polkit to switch profiles or toggle the front light bar. It can also report the ITE keyboard lighting state through `e20-lightbar` and save or remove the system-wide keyboard preset through `e20-keyboard`. Only the boot service applies this preset before login. See [keyboard lighting at startup](../GUIDE.md#keyboard-lighting-before-login). Other processes in the same session can make these requests.

The helpers live in `/usr/lib/xmg-control-center`. Advanced operations go through `e20-advanced` and require administrator approval. There is no passwordless polkit rule for this helper. The driver never writes power limits or voltages. Modules from 0.3.0 onward cannot force fan boost.

## Hardware profiles and compatibility

Writing to `xmg_command` requires `controls=1` and `CAP_SYS_ADMIN`. Supply the expected current profile and the requested profile separated by a colon, for example `balanced:enthusiast`. Valid names are `balanced`, `enthusiast` and `overboost`.

The two-name format remains AC-only. Starting with module 0.4.0, the explicit form `battery:balanced:enthusiast` requires AC0 to report offline, the EC AC bit to be clear and the EC limits to be 50/50 W. A missing power reading blocks the operation. The helper also checks Linux limits and confirms the requested hardware mode twice. An uncertain battery write never triggers another write. The command can only select a named profile. It grants no access to fan, lighting, power limit or voltage registers. In addition to simulator tests, the E20 running module 0.4.0 completed two software changes on battery with automatic fans. A tray selection changed Overboost to Enthusiast and workload switching returned Enthusiast to Balanced. CPU limits stayed at 50/50 W throughout. The physical button selected Overboost separately. Peak performance on battery was not measured.

The module checks the requested power source, controller availability and the current profile while holding the same lock it uses to send the command. If it detects a profile change, it stops. The physical button and firmware operate independently of this lock. A button press after the last read can still coincide with the command.

### Balanced at boot

The firmware can report Balanced as `0xB0` at startup. Since 0.2.0 the module accepts this value only if the adjacent byte is `0x6C` and the EC reports power limits of 35 W and 60 W. It rejects inconsistent readings and the variant with the forced fan boost bit set. After checking the limits, it reads the raw mode byte again. The driver never sends `0xB0` as a command.

### Restoring a profile

The helper supplies the expected current profile even when restoring a previous setting. If it detects another selection while the controller settles, it cancels the restore. An ambiguous response never triggers a retry using the older protocol.

With modules 0.2.0 and 0.2.1 already loaded, the helper performs an extra check in user space and sends only the requested name. Only these versions can stop a previously forced fan boost. From 0.3.0 onward the driver still reports the boost bit as `external`.

## Diagnostics

Run these checks to compare the installed module, the loaded module and the application's view of the hardware.

```sh
dkms status
modinfo xmg_e20
cat /sys/module/xmg_e20/version
xmg-control-center --diagnose
```

A successful build does not guarantee that Secure Boot will allow the module to load. The version on disk can differ from the one in `/sys/module/xmg_e20/version`. Updating the helpers leaves the running module's checks in place until the next load.

Control Center 0.7.5 and its helpers support modules 0.2.0, 0.2.1, 0.3.0, 0.3.1 and 0.4.0. Fan curve release diagnostics first appeared in 0.2.1 and WMI statistics in 0.3.1.

### WMI statistics

`xmg_stats` returns a consistent, read-only snapshot. Counters start when the driver binds to the device and stay in RAM across suspend. Reading them issues no WMI transactions and leaves the counters unchanged. The read uses the driver's mutex and may wait for an operation in progress.

| `v1` fields | What they measure |
| --- | --- |
| `reads`, `writes` | All attempted WMI transactions, including failed attempts. |
| `errors` | Transport errors, invalid read responses and mismatched write echoes. Commands rejected before transmission and differences between expected values and readback are excluded. |
| `wire_ns`, `wire_peak_ns` | Total and longest duration of individual WMI transactions, in nanoseconds. One request may involve several transactions. |
| `locks`, `wait_ns`, `wait_peak_ns` | Number of mutex acquisitions, total wait time and longest wait, in nanoseconds. |
| `retries`, `recoveries` | Watchdog retries after a failed fan curve release and the number of successful retries. These exclude the initial release attempt and manual requests. |

The monotonic clock excludes time spent suspended. Read `xmg_curve_event` for the outcome of the latest trial.

### Read-only EC attributes

These attributes appear on the WMI device bound to `xmg-e20`. They accept no user-supplied register addresses. During a fan curve trial or restoration, the fan field in `xmg_status` can report `curve`.

#### `xmg_telemetry`

A single `v1` line reports raw status, ACIC, application and notification bits, PL1 and PL2, family and variant, temperatures, fan steps, requests, target, counters and both RPM readings.

The driver performs up to 27 WMI operations on byte pairs. It discards the sample if it detects a change in project ID, state, power source or limits. Sequential reads can miss a change that reverses between samples. Raw limits and profile values, including B0, never authorize a command.

* `gpu_misses` reports the counter at `069D`. `gpu_skip` reports only bit 3 of `045B` (GC6I).
* The EC filters temperature readings. The GPU path can retain the previous value, skip a read or substitute 32 when the counter reaches 10. The driver reads these indicators in sequence, so they provide clues about data quality without guaranteeing a fresh sample.
* The second thermal path also reads `0620`, `0626`, `0874` and `087C`. The aggregate value at `045C` is the second byte of the read at `045B`. These fields do not affect consistency checks or command availability.

#### `xmg_battery_info`

This attribute returns XIF1, XIF2 and CYCN from the EC. It requires valid BPST and BSOK, checks the capacity pair twice and rejects missing or sentinel values. A sample takes up to nine reads. The app displays a CYCN value of 65535 as unavailable.

#### `xmg_lightbar_info`

This attribute distinguishes `off`, `fixed`, `sequence` and `conditional` using the existing light bar status read. The usual power and hardware support checks apply. The helpers continue to use `xmg_lightbar`.

#### Sampling limits

The driver allows one new `xmg_telemetry` read and one new `xmg_battery_info` read every three seconds. It checks elapsed time after each WMI call and stops the sequence at two seconds. A call already in progress can run longer.

The driver mutex serializes access. Extended diagnostics pause during fan curve trials, recovery and suspend. The diagnostics page leaves the application bit untouched and never accesses the physical output registers.

### Window monitoring and hwmon

The read-only `xmg_monitor` attribute combines status, both fan speeds in order, trial state and the last release event in one line.

```text
v1|balanced auto rw|2067 2055|idle|v1 cpu 422 1 0
```

The module reads the mode before and after the two tachometers and checks the power source. It discards the pair if either speed exceeds 12,000 RPM or collection takes one second or more. Sequential WMI reads can miss a change that reverses between reads. A monitor sample never authorizes a write. Reading `xmg_status` always queries the controller.

The `xmge20` hwmon device exposes `fan1_input`, `fan2_input`, `temp1_input` and `temp2_input` with labels. CPU and GPU temperatures come from the EC in thousandths of a degree Celsius. Accepted samples range from 1 to 125 °C. For the GPU, the module checks GC6I and the missed-response counter before and after the temperature read. These checks cannot guarantee freshness. The module never queries the GPU directly. Temperature reporting through hwmon pauses during a trial or recovery.

Fan speed pairs and temperatures have a one-second cache separate from command checks. A transport error, any write attempt with a possible effect, a mode change detected through `xmg_status` or suspend invalidates the cache. The window cannot use an hwmon sample that lacks a hardware profile.

## Experimental controls

The read-only `xmg_curve_check` attribute checks EC conditions and returns one of `ready`, `ac`, `busy`, `balanced`, `limits`, `warm`, `sensor`, `layout` or `readonly`. Transport failures surface as errors. Reads must be at least three seconds apart. Even `ready` grants no permission for a later write. The app and the administrator helper also compare the two CPU power limits reported by Linux.

Writing to `xmg_curve` or `xmg_bar_style` requires `controls=1` and `CAP_SYS_ADMIN`. Each command has a fixed length and may end with a line feed. The user-space helper accepts only complete keywords or lowercase hexadecimal digits. The module fixes the register addresses.

On the tested path in the second register bank, EC firmware 1.18 reads two bytes and writes only the first. The request also preserves the adjacent byte. For every change the driver checks the original value, validates the response and reads the value back.

### Keyboard idle timer

Only administrators can read `xmg_keyboard_idle` on the tested model. The `ticks` field is the 16-bit inactivity counter used by firmware routine A722. Its high byte is at `08A5`, so the byte order is the reverse of the WMI pair. The counter tracks inactivity without recording keystrokes. The `index` field comes from `0826` and cannot tell you the USB keyboard's brightness. The GUI does not poll this attribute.

`xmg_keyboard_keepawake` reports `on`, `off`, `readonly` or `error`. Changing it to `on` or `off` requires `controls=1` and `CAP_SYS_ADMIN`. The administrator helper `e20-advanced` accepts `keyboard:on` and `keyboard:off`. It manages only the `keyboard_keepawake=1` option in `/etc/modprobe.d/xmg-e20-keyboard.conf` and refuses to overwrite an unrelated configuration. In read-only mode the option issues no commands.

When enabled on AC power with automatic fan control, the driver normally checks the counter every 120 seconds.

1. Below 256 ticks, one read is enough. From 256 through 594 ticks, the driver checks the conditions again and confirms the counter before clearing only its high byte at a fixed address.
2. It validates the response and reads the pair back. It leaves the AP bit, fan table and brightness index untouched. An unlit keyboard stays off.
3. If a transient error occurs before transmission, the driver retries after 5 seconds and then after 15 seconds before returning to the 120-second interval. It skips unusable samples. An uncertain write or unexpected format stops the worker until you enable it again or reload the module. A runtime error leaves the saved boot option unchanged.

The worker stops on suspend or module removal. If enabled, its first check after resume is scheduled five seconds later. Disabling the option or unplugging AC can let the firmware timer continue from its remaining time. EC 1.18 uses a limit of 600 ticks. The actual timeout depends on the EC clock. WMI errors, concurrent activity, suspend or system delays can interrupt keep-awake operation.

The ITE device reports brightness separately. After a confirmed USB command, `xmg_keyboard_hint` accepts `dark` to pause checks or `normal` to resume them. The timer must already be enabled and free of errors. The hint stays in RAM until resume or timer reconfiguration. It never changes brightness. Without a hint, the driver does not infer that the keyboard is off from the EC index.

### Balanced fan curve trial

**Factory control is the default.** The editor tests a single five-point curve shared by both fans. Every preset, including Custom, has a nominal trial duration of 30 seconds. The app never reapplies a trial at sign-in.

The **Enhanced** preset proposes 35%, 40%, 50%, 60% and 65%. The graph shows the two factory fan requests separately and flags any point below a factory request. The firmware may keep the fans spinning even at step zero.

| Step | 1 | 2 | 3 | 4 | 5 |
| --- | ---: | ---: | ---: | ---: | ---: |
| Minimum | 30% | 30% | 36% | 45% | 60% |
| Maximum | 65% | 65% | 65% | 65% | 65% |

Each level must be at least as high as the previous one. `xmg_curve` accepts `trial:` followed by five hexadecimal bytes, one per percentage level, or `restore`. A read returns `idle`, `active` followed by the remaining seconds and five decimal levels, or `recovering`.

#### Conditions for starting a trial

* The driver accepts only variants 1 and 2 of families `5B8F`, `5B9F` and `5BAF`. It requires mode `A0` or `B0`, adjacent byte `6C` and EC limits of 35 W and 60 W. Both Linux and the EC must report AC power.
* The driver rejects forced fan boost, an existing application request, error flags, active secondary power limits and missing or suspended GPU readings. It also rejects a CPU temperature of 75 °C or higher or a GPU temperature of 68 °C or higher.
* The driver checks GC6I and the missed-response counter before and after the GPU sample, including during periodic checks. Reads remain sequential.

The EC stores twice the displayed level in bytes `0743` through `0747`. The driver saves the original values in RAM and sets bit 0 of `0741` last. While this bit is set, the firmware can redirect the physical profile button to an application event.

#### Ending a trial and recovering from errors

The kernel worker checks conditions about once a second, plus the time needed for reads. At expiry or on a failed check it clears the application bit first, then restores only the values it still controls. It leaves any byte changed by another writer alone. If communication is uncertain, the module stays in `recovering` and retries.

* Profile changes, light bar commands and extended sampling are blocked during a trial and recovery. Both tachometers remain readable during an active trial.
* At expiry and during recovery, status, monitor and hwmon reads return `EBUSY` to give restoration priority. You can still read `xmg_curve`, `xmg_curve_event` and `xmg_stats`.
* Suspend requires a successful restore. On exit, the driver tries to restore the values up to three times.

**The 30-second timeout is not a real-time guarantee.** Persistent errors, a kernel crash or another hardware manager can prevent restoration. The profile button may remain unavailable. If the driver cannot confirm the return to automatic fan control, stop issuing commands and reboot. Do not start another EC manager.

### Last fan curve release

Since 0.2.1 the optional read-only `xmg_curve_event` attribute records the first release reason, seconds since boot including suspend, the attempt count and whether restoration is pending. It keeps only the latest event in RAM. Reading it issues no WMI transactions. It returns `v1 none` when the module loads and when a new trial starts.

For example, `v1 gpu 3512 2 0` means that the GPU temperature threshold triggered the first release attempt 3,512 seconds after boot. The driver made two attempts and no restoration is pending. A final `1` means recovery is still in progress. The count includes the first attempt and stops increasing at the counter's maximum. Retries preserve the original reason and timestamp.

| Reason | Meaning |
| --- | --- |
| `expired`, `manual` | Nominal timeout or explicit stop request |
| `suspend`, `exit` | System suspend or driver shutdown |
| `cpu`, `gpu` | The EC reported a temperature at the CPU or GPU limit |
| `power`, `profile`, `limits` | Loss of AC power, incompatible mode or changed power limits |
| `sensor`, `table`, `guard` | Unavailable sensor, changed table or another unmet condition |
| `comm`, `timeout`, `start` | Communication failure, slow check or unconfirmed activation |

The final check verifies the table, reads the mode again and confirms AC power. For the startup Balanced code, the module also rereads the mode after checking the limits. Each critical phase has a two-second window. An in-flight WMI call can exceed that window, so a slow check may prevent or interrupt a trial. Release remains possible after the timeout and on battery power.

A successful release means the driver relinquished the values it still controlled. Actual fan speeds also depend on firmware timing and hysteresis.

### Front light bar

Reading `xmg_bar_style` returns `fixed`, `sequence`, `conditional` or `off` followed by the three stored channels in hexadecimal. Writing `rainbow` or `rgb:` followed by three RGB bytes turns the bar on. Each channel must be between 0 and 36 in decimal, with at least one channel above zero. The separate on/off switch still uses `xmg_lightbar`. These commands leave the USB keyboard untouched.

On revision 2, the driver selects the effect with bit 7, clears only bit 2 to turn the light on and preserves bits 0, 3 and 6. It rejects conditional or transitional states indicated by bits 1, 4 and 5.

Before changing each channel, the driver rereads the control byte. It rechecks AC power after the final read and applies a two-second window per byte. It writes the required channels first and the control byte last. On failure it tries to restore only the bytes it still controls. Restoration remains possible on battery power.

The read-only `xmg_bar_details` attribute returns a `v1` line with the control byte in hexadecimal, a command compatibility flag, the effect type and the three stored RGB values. The flag covers mode compatibility only. Power, permission and controller state checks still apply.

Addresses `0748` through `074B` and the channel order match the [Linux Uniwill driver](https://raw.githubusercontent.com/torvalds/linux/master/drivers/platform/x86/uniwill/uniwill-acpi.c). The channel limit of 36 is a conservative choice for initial testing on this chassis. Rainbow mode uses the controller's internal sequence and its own scale. The visual check covered switching the bar on and off. Colour accuracy, brightness and timing still need verification on the laptop.

## Build and offline tests

Run the driver tests from the project root.

```sh
python3 -B -m unittest discover -s driver
```

The tests use synthetic data, require no administrator privileges and load no kernel modules. The C tests exercise production logic with simulated WMI transport. They cover rejected commands, interrupted reads, lost responses after a write and loss of AC power.

The sampling test checks register order, value formatting, intermediate failures, concurrent changes, timing limits and blocked access. The Python suite also compiles `test_curves.c` with the module's profile checks and an in-memory transport. It covers both Balanced codes, supported families and variants, both sensors, response time, interference from the physical button and recovery after repeated errors.

The optional read-only observer in `driver/observe` is for diagnostics only. It shares `driver/e20/wmi_transport.h` with the main driver, so keep both directories in their original relative positions. The DKMS package installs only `xmg_e20`.
