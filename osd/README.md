# KDE profile indicator 0.7.5

Press the laptop's profile button and Plasma Wayland shows the mode confirmed by the controller for two seconds. If the change turns off automatic profile switching, the overlay also explains the change for four seconds. Turning switching back on in Performance or the tray shows a four-second confirmation. The overlay appears at the top left of the active screen, leaves mouse and keyboard input alone and reserves no desktop space. Automatic workload changes stay silent. The tray follows external changes without opening the window.

## Start and preview

Plasma starts `xmg-profile-osd` at sign-in through `/etc/xdg/autostart/xmg-profile-osd.desktop`. You can turn it off under **System Settings → Autostart**. It runs as your user, with one instance per session. The hidden `/usr/share/applications/xmg-profile-osd.desktop` entry identifies the component to the desktop portal.

To check the version and preview the overlay without switching the laptop's profile, run these as your desktop user.

```sh
xmg-profile-osd --version
xmg-profile-osd --preview Enthusiast
xmg-profile-osd --preview manual-Overboost
xmg-profile-osd --preview auto-on
```

The installer restarts previously active KDE services after a verified upgrade with a compatible driver loaded. After a manual package upgrade, sign out of Plasma and back in to restart the indicator and the app. In particular, an indicator left running from 0.3.0 cannot acknowledge the newer protocol. The app cancels a request if an active indicator fails to acknowledge it. When the indicator is absent, explicit selections in the app remain available. Button synchronization and automatic Linux power rules require the indicator.

## How it detects a profile change

The E20 firmware switches profiles independently of the app. The tested laptop provides no reliable button event, so the indicator observes the driver without intercepting keystrokes.

1. Every 275 ms, the indicator checks both powercap limits. A change triggers an early driver read. The displayed profile name comes from `xmg_status`.
2. Two consistent readings confirm the mode. Startup, power source changes and long pauses establish a new baseline without generating an alert. When the limits agree, periodic driver checks run every 15 seconds.
3. For each selection, Control Center sends a request ID, a start message and the outcome over a private session socket. The indicator acknowledges both stages. The socket cannot issue controller commands. Losing the final acknowledgement does not cause a second hardware command.
4. A confirmed XMG change or a change to the Linux `ActiveProfile` property prompts the tray to refresh. This notification does not relaunch the app after **Quit**.
5. Control Center sends a separate display message when the workload monitor yields to a manual change or the user turns switching back on. The message cannot change settings or reserve a profile. If the two observers report the same transition in different orders, the longer explanation takes priority.

A change made by another program can look like a button press. Several rapid presses may produce only the last stable mode. The indicator skips alerts for unknown machines or drivers.

## Sync with XMG

Under **Power → Linux profiles**, enable **Sync with XMG** to follow the next confirmed hardware change on AC or battery. The default is off. Balanced and Enthusiast request the Linux Balanced profile. Overboost requests Performance. The preference is stored in `$XDG_CONFIG_HOME/xmg-control-center/sync-profiles`, normally under `~/.config`.

The indicator waits 650 ms after confirmation. It then rechecks the power source, preference, hardware profile, automatic fan state, the current Linux profile and, on AC only, both CPU limits. On battery several modes share the same limits, so the indicator uses the confirmed mode from the driver. This updates Linux without sending an XMG command. If the limits are temporarily missing, it can retry those reads for up to another 2.5 seconds.

A newer Linux selection cancels a pending request. A Linux profile explicitly chosen in a personal profile takes precedence even after a long authentication prompt. The indicator uses the Power Profiles service over D-Bus and checks `ActiveProfile` for a limited time after each request. It logs uncertain outcomes in the user journal without resending the command. Login restoration and workload switching coordinate to avoid overlapping requests.

## Switching between AC and battery

**Power source changes** stores its rule in `supply-profiles` next to `sync-profiles`. The `v1` line records an enable flag (`0` or `1`), then the AC and battery profiles. Accepted names are `power-saver`, `balanced` and `performance`. The rule starts disabled.

The first sample sets the baseline. A transition must last at least 2.5 seconds. After suspend, the stability interval starts again. When XMG sync is off, a hardware mode change leaves a pending power source rule in place. A manual selection or preference change cancels an outdated decision. At sign-in, restoration consults this rule only when Linux profile restoration is enabled.

## Keyboard idle events

KIdleTime sends an idle notification after 60 seconds. The indicator then requests one notification for the next activity. It forwards those two edges to the running Control Center on its session bus without starting the app, capturing keys or sending a lighting command. The Control Center checks the ITE state, user preference and power source before acting.

## Build and test

Use CMake 3.18+, a C++17 compiler, Qt 6.6+ with D-Bus, KF6 IdleTime and LayerShellQt 6.6+. Cross-process tests also require Rust and `dbus-daemon`. From the repository root, build and test just the indicator.

```sh
cmake -S osd -B target/osd -DCMAKE_BUILD_TYPE=Release -DBUILD_TESTING=ON
cmake --build target/osd --parallel 1
ctest --test-dir target/osd --output-on-failure
```

The tests use a simulated controller, a controllable clock, temporary directories and a private bus with test services. One test checks acknowledgements between the Rust client and Qt receiver. The suite needs no live KDE session and leaves the laptop's profiles unchanged.
