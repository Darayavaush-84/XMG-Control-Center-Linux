#!/usr/bin/python3 -ISB
"""Explicit administrator requests only. No local password-free policy."""
import errno
import fcntl
import os
from pathlib import Path
import re
import stat
import sys
import tempfile

DRIVER = Path("/sys/bus/wmi/drivers/xmg-e20")
MODULE = Path("/sys/module/xmg_e20")
DRIVER_VERSIONS = ("0.2.0", "0.2.1", "0.3.0", "0.3.1", "0.4.0")
GUID = "ABBC0F6F-8EA1-11D1-00A0-C90629100000-"
AC = Path("/sys/class/power_supply/AC0")
CPU = Path("/sys/class/powercap/intel-rapl:0")
LOCK = "/usr/lib/xmg-control-center/e20-control"


def read(path):
    return path.read_text(encoding="ascii").strip()


def device():
    if (DRIVER / "module").resolve(strict=True) != MODULE or read(MODULE / "version") not in DRIVER_VERSIONS:
        raise ValueError("driver")
    (node,) = DRIVER.glob(GUID + "*")
    if read(node / "object_id") != "BC" or read(node / "instance_count") != "10":
        raise ValueError("device")
    return node


KEEP_FILE = Path("/etc/modprobe.d/xmg-e20-keyboard.conf")
KEEP_OPTION = "options xmg_e20 keyboard_keepawake=1\n"


def keep_configured():
    try:
        info = KEEP_FILE.lstat()
    except FileNotFoundError:
        return False
    if (not stat.S_ISREG(info.st_mode) or info.st_uid != 0 or info.st_mode & 0o022 or
            info.st_size != len(KEEP_OPTION) or KEEP_FILE.read_bytes() != KEEP_OPTION.encode()):
        raise ValueError("unrecognized keyboard configuration")
    return True


def set_keepawake(path, target):
    # The file belongs to this single switch. Never replace custom options.
    current = read(path)
    if current not in ("on", "off", "error"):
        return 3
    saved = keep_configured()
    try:
        issue(path, target)
        if read(path) != target:
            raise OSError("keyboard timer not confirmed")
        if target == "on" and not saved:
            with tempfile.NamedTemporaryFile(dir=KEEP_FILE.parent) as tmp:
                tmp.write(KEEP_OPTION.encode())
                tmp.flush()
                os.fchmod(tmp.fileno(), 0o644)
                os.fsync(tmp.fileno())
                os.link(tmp.name, KEEP_FILE)
        elif target == "off" and saved:
            KEEP_FILE.unlink()
    except OSError:
        # Never leave a new, unsaved setting running after a storage failure.
        if current == "error" or current != target:
            issue(path, "on" if current == "on" else "off")
        raise
    return 0


def parse(command):
    if command in ("keyboard:on", "keyboard:off"):
        return "xmg_keyboard_keepawake", command.split(":")[1]
    if command == "restore":
        return "xmg_curve", None
    if command == "rainbow":
        return "xmg_bar_style", None
    if re.fullmatch(r"trial:[0-9a-f]{10}", command):
        points = list(bytes.fromhex(command[6:]))
        if points == sorted(points) and all(f <= p <= 65 for f, p in zip((30, 30, 36, 45, 60), points)):
            return "xmg_curve", points
    if re.fullmatch(r"rgb:[0-9a-f]{6}", command):
        if 0 < max(bytes.fromhex(command[4:])) <= 36:
            return "xmg_bar_style", command[4:]
    return None


def balanced():
    return all(read(CPU / key) == value for key, value in (
        ("name", "package-0"), ("enabled", "1"),
        ("constraint_0_name", "long_term"), ("constraint_1_name", "short_term"),
        ("constraint_0_power_limit_uw", "35000000"), ("constraint_1_power_limit_uw", "60000000"),
    ))


def issue(path, command):
    fd = os.open(path, os.O_WRONLY | os.O_CLOEXEC | os.O_NOFOLLOW)
    try:
        data = (command + "\n").encode("ascii")
        if os.write(fd, data) != len(data):
            raise OSError("short sysfs write")
    finally:
        os.close(fd)


def restore(path):
    # The watchdog can complete while the authorization prompt is open.
    # An unreadable status must not prevent a manual recovery attempt.
    try:
        if read(path) == "idle":
            return 0
    except (OSError, ValueError):
        pass
    issue(path, "restore")
    return 0 if read(path) == "idle" else 6


def remaining(path, points):
    parts = read(path).split()
    if (len(parts) != 7 or parts[0] != "active" or
            parts[2:] != list(map(str, points)) or not re.fullmatch(r"[1-9]|[12][0-9]|30", parts[1])):
        return 0
    return int(parts[1])


def apply(command):
    decoded = parse(command)
    if not decoded:
        return 2
    node = device()
    name, expected = decoded
    path = node / name
    if name == "xmg_keyboard_keepawake":
        return set_keepawake(path, expected)
    # Cancellation must work even after the AC cord is removed.
    if command == "restore":
        return restore(path)
    status = read(node / "xmg_status")
    if (read(AC / "type") != "Mains" or read(AC / "online") != "1" or
            status not in {f"{m} auto rw" for m in ("balanced", "enthusiast", "overboost")} or
            read(node / "xmg_curve") != "idle"):
        return 3
    if name == "xmg_curve":
        if status != "balanced auto rw" or not balanced():
            return 4
        if read(node / "xmg_status") != status or not balanced():
            return 4
        # A rejected store must never cancel an unrelated trial.
        issue(path, command)
        try:
            first = remaining(path, expected)
            if (first and read(node / "xmg_status") == "balanced curve rw" and balanced()
                    and read(AC / "online") == "1" and 1 <= remaining(path, expected) <= first):
                return 0
        except (ValueError, OSError):
            pass
        restore(path)
        return 6
    issue(path, command)
    value = read(path).split()
    if expected is None:
        return 0 if len(value) == 2 and value[0] == "sequence" and re.fullmatch("[0-9a-f]{6}", value[1]) else 6
    return 0 if value == ["fixed", expected] else 6


def main(args):
    if os.geteuid() != 0 or len(args) != 1 or not parse(args[0]):
        return 2
    try:
        with open(LOCK, "rb") as lock:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            return apply(args[0])
    except OSError as err:
        if err.errno in (errno.EBUSY, errno.EAGAIN, errno.ENODEV, errno.EPERM):
            return 3
        if err.errno in (errno.ERANGE, errno.ENODATA, errno.EOPNOTSUPP):
            return 7
        return 6
    except ValueError:
        return 6


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
