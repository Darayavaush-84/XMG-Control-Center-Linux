#!/usr/bin/python3 -ISB
"""Only named commands on one bound E20. No paths or numbers from the caller."""
import errno
import os
import sys
import time
from pathlib import Path

BUS = Path("/sys/bus/wmi")
MODULE = Path("/sys/module/xmg_e20")
DRIVER_VERSIONS = ("0.2.0", "0.2.1", "0.3.0", "0.3.1", "0.4.0")
GUID = "ABBC0F6F-8EA1-11D1-00A0-C90629100000"
RAPL = Path("/sys/class/powercap/intel-rapl:0")
AC = Path("/sys/class/power_supply/AC0")
PROFILES = {
    "balanced": (35_000_000, 60_000_000),
    "enthusiast": (55_000_000, 80_000_000),
    "overboost": (120_000_000, 120_000_000),
}
COMMANDS = (*PROFILES, "auto")


def read(path):
    return path.read_text(encoding="ascii").strip()


def device():
    if read(MODULE / "version") not in DRIVER_VERSIONS:
        raise ValueError("driver")
    matches = [
        p for p in (BUS / "devices").glob(GUID + "-*")
        if (p / "driver").resolve() == (BUS / "drivers/xmg-e20").resolve()
        and (p / "driver/module").resolve() == MODULE
        and read(p / "object_id") == "BC"
        and read(p / "instance_count") == "10"
    ]
    if len(matches) != 1:
        raise ValueError("device")
    return matches[0]


def online():
    return read(AC / "type") == "Mains" and read(AC / "online") == "1"


def limits():
    for key, value in (("name", "package-0"), ("enabled", "1"),
                       ("constraint_0_name", "long_term"), ("constraint_1_name", "short_term")):
        if read(RAPL / key) != value:
            raise ValueError("powercap")
    return tuple(int(read(RAPL / f"constraint_{i}_power_limit_uw")) for i in (0, 1))


def battery_ready():
    return (read(MODULE / "version") == "0.4.0" and read(AC / "type") == "Mains"
            and read(AC / "online") == "0" and limits() == (50_000_000, 50_000_000))


def issue(node, command, expected, battery=False):
    if command not in COMMANDS or expected not in PROFILES:
        raise ValueError("command")
    version = read(MODULE / "version")
    if version not in DRIVER_VERSIONS or (command == "auto" and version in ("0.3.0", "0.3.1", "0.4.0")):
        raise ValueError("protocol")
    # Open an existing sysfs attribute. Never create or truncate a file.
    fd = os.open(node / "xmg_command", os.O_WRONLY | os.O_CLOEXEC | os.O_NOFOLLOW)
    try:
        # Keep a final fresh read even with a legacy loaded module. Never
        # fall back to the old protocol after an ambiguous response.
        payload = f"{expected}:{command}" if version in ("0.3.0", "0.3.1", "0.4.0") else command
        if battery:
            if command not in PROFILES or version != "0.4.0" or not battery_ready():
                raise OSError(errno.EAGAIN, "battery state changed")
            payload = "battery:" + payload
        data = (payload + "\n").encode("ascii")
        fan = "boost" if command == "auto" else "auto"
        if ((command != "auto" and not battery and not online()) or
                read(node / "xmg_status") != f"{expected} {fan} rw"):
            raise OSError(errno.EAGAIN, "profile changed")
        if os.write(fd, data) != len(data):
            raise OSError("short sysfs write")
    finally:
        os.close(fd)


def steady(node, mode):
    # True = confirmed, False = limits timed out without losing the target.
    # None means ownership was lost. Even if the target then reappears,
    # never reverse an observed external selection.
    state = node / "xmg_status"
    expected = f"{mode} auto rw"
    for attempt in range(20):
        if not online():
            return None
        if limits() == PROFILES[mode]:
            time.sleep(0.1)
            if read(state) != expected:
                return None
            if limits() == PROFILES[mode]:
                return True if online() and read(state) == expected else None
        elif attempt % 4 == 3 and read(state) != expected:
            return None
        time.sleep(0.2)
    return False


def apply(command, expected):
    if command not in COMMANDS or expected not in PROFILES:
        return 2
    node = device()
    state = node / "xmg_status"
    initial = read(state)
    if command == "auto":
        valid = {f"{m} auto rw" for m in PROFILES}
        if initial in valid:
            return 0
        if initial != f"{expected} boost rw":
            return 3
        issue(node, "auto", expected)
        return 0 if read(state) in valid else 6
    if initial != f"{expected} auto rw" or not online():
        return 3
    if limits() != PROFILES[expected] or limits() != PROFILES[expected]:
        return 4
    if read(state) != initial or not online():
        return 3
    if command == expected:
        return 0
    issue(node, command, expected)
    settled = steady(node, command)
    if settled is None:
        return 6
    if settled:
        return 0
    # Leave an intervening physical selection alone. No raw limit writes.
    if online() and read(state) == f"{command} auto rw":
        issue(node, expected, command)
        if steady(node, expected):
            return 5
    return 6


def apply_battery(command, expected):
    # A shared limit is a guard only. Confirm the mode directly, twice.
    # An unconfirmed write never causes a retry or a rollback across supplies.
    if command not in PROFILES or expected not in PROFILES:
        return 2
    node = device()
    state = node / "xmg_status"
    if not battery_ready() or read(state) != f"{expected} auto rw":
        return 3
    if command == expected:
        return 0
    issue(node, command, expected, battery=True)
    for _ in range(2):
        time.sleep(0.1)
        if not battery_ready() or read(state) != f"{command} auto rw":
            return 6
    return 0


def main(args):
    if os.geteuid() != 0:
        return 2
    try:
        if len(args) == 3 and args[2] == "battery":
            return apply_battery(*args[:2])
        return apply(*args) if len(args) == 2 else 2
    except OSError as error:
        return 3 if error.errno in (errno.EAGAIN, errno.EBUSY, errno.ENODEV) else 6
    except ValueError:
        return 6


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
