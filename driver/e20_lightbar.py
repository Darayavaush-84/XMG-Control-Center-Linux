#!/usr/bin/python3 -ISB
"""Local E20 bar switch and optional volatile keyboard sleep hint."""

import os
from builtins import open as open_config
import pwd
import stat
import sys
from pathlib import Path

MODULE = Path("/sys/module/xmg_e20")
DRIVER_VERSIONS = ("0.2.0", "0.2.1", "0.3.0", "0.3.1", "0.4.0")
DRIVER = Path("/sys/bus/wmi/drivers/xmg-e20")
GUID = "ABBC0F6F-8EA1-11D1-00A0-C90629100000-"
AC = Path("/sys/class/power_supply/AC0/online")


def attribute():
    if (DRIVER / "module").resolve(strict=True) != MODULE or (
        MODULE / "version"
    ).read_text(encoding="ascii").strip() not in DRIVER_VERSIONS:
        raise ValueError("driver")
    (node,) = DRIVER.glob(GUID + "*")
    if (node / "object_id").read_text().strip() != "BC":
        raise ValueError("object")
    if (node / "instance_count").read_text().strip() != "10":
        raise ValueError("instance")
    return node / "xmg_lightbar"


def authorized():
    if os.geteuid() != 0:
        return False
    try:
        uid = int(os.environ["PKEXEC_UID"])
        if uid <= 0 or str(uid) != os.environ["PKEXEC_UID"]:
            return False
        with open_config("/etc/xmg-e20.user", encoding="utf-8") as file:
            st = os.fstat(file.fileno())
            if not stat.S_ISREG(st.st_mode) or st.st_uid or st.st_mode & 0o022:
                return False
            return file.read(512) == f"{uid}:{pwd.getpwuid(uid).pw_name}\n"
    except (OSError, KeyError, ValueError, OverflowError):
        return False


def main(args):
    if not authorized():
        return 2
    hints = {"keyboard:dark": "dark", "keyboard:normal": "normal"}
    if len(args) != 1 or args[0] not in ("on", "off", *hints):
        return 2
    try:
        if args[0] in hints:
            # Never write a keepawake authorization, a config file or a
            # brightness value. Only a hint to the already enabled worker.
            lightbar = attribute()
            if (MODULE / "version").read_text(encoding="ascii").strip() not in ("0.3.0", "0.3.1", "0.4.0"):
                return 3
            node = lightbar.with_name("xmg_keyboard_hint")
            if node.with_name("xmg_keyboard_keepawake").read_text().strip() != "on":
                return 3
            target, valid = hints[args[0]], ("dark", "normal")
        else:
            if AC.read_text().strip() != "1":
                return 3
            node = attribute()
            target, valid = args[0], ("on", "off")
        state = node.read_text().strip()
        if state not in valid:
            return 3
        if state == target:
            return 0
        data = (target + "\n").encode("ascii")
        fd = os.open(node, os.O_WRONLY | os.O_CLOEXEC | os.O_NOFOLLOW)
        try:
            if os.write(fd, data) != len(data):
                return 6
        finally:
            os.close(fd)
        return 0 if node.read_text().strip() == target else 6
    except (OSError, ValueError, KeyError):
        return 6


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
