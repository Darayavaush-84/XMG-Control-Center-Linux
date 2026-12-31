#!/usr/bin/python3 -ISB
"""Local E20 profile selection. No fan controls or arbitrary commands."""
import fcntl
import os
from builtins import open as open_config
import pwd
import stat
import sys

CONTROL = "/usr/lib/xmg-control-center/e20-control"
MODES = ("balanced", "enthusiast", "overboost")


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
    if (len(args) != 2 and not (len(args) == 3 and args[2] == "battery")) or any(
            arg not in MODES for arg in args[:2]):
        return 2
    try:
        # Serialize requests until the controller and both limits settle.
        with open(CONTROL, "rb") as control:
            fcntl.flock(control, fcntl.LOCK_EX | fcntl.LOCK_NB)
            os.set_inheritable(control.fileno(), True)
            os.execve(CONTROL, [CONTROL, *args], {})
    except BlockingIOError:
        return 3
    except (OSError, KeyError):
        return 6


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
