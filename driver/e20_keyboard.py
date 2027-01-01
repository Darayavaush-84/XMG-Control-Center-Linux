#!/usr/bin/python3 -ISB
"""Store a bounded keyboard preset for the authorized local E20 account.
Only the boot service applies it. Never open a home directory as root.
"""
import fcntl
import os
from pathlib import Path
import runpy
import stat
import sys
import tempfile
import time

ROOT = Path("/usr/lib/xmg-control-center")
CONFIG = Path("/etc/xmg-e20-keyboard-boot.conf")
ACCOUNT = Path("/etc/xmg-e20.user")
AC = Path("/sys/class/power_supply/AC0/online")


def checked(path):
    st = path.lstat()
    if not stat.S_ISREG(st.st_mode) or st.st_uid or st.st_mode & 0o022 or st.st_size > 512:
        raise ValueError("untrusted keyboard settings")
    return path.read_bytes().decode("ascii")


def validate(args, ite):
    if not 3 <= len(args) <= 7 or args[0] not in ("0", "1"):
        raise ValueError("invalid battery option")
    kind = args[1]
    if any(not s.isascii() or not s.isdecimal() or len(s) > 3 or str(int(s)) != s
           for s in args[2:]):
        raise ValueError("invalid keyboard values")
    values = list(map(int, args[2:]))
    if kind == "level" and len(values) == 1 and values[0] <= 50:
        return
    if kind == "rgb" and len(values) == 4 and 1 <= values[3] <= 50:
        ite["rgb_row"](values[:3])
        return
    if kind == "effect" and len(values) == 5:
        ite["effect_packet"](*values)
        return
    raise ValueError("invalid keyboard command")


def save(args):
    if args == ["disable"]:
        CONFIG.unlink(missing_ok=True)
        return
    validate(args, runpy.run_path(str(ROOT / "ite-lights.py")))
    runpy.run_path(str(ROOT / "e20-turbo"))["check_machine"]()
    data = " ".join(["v1", os.environ["PKEXEC_UID"], *args]) + "\n"
    with tempfile.NamedTemporaryFile(dir=CONFIG.parent, delete=False) as out:
        temp = Path(out.name)
        try:
            out.write(data.encode("ascii"))
            out.flush()
            os.fchmod(out.fileno(), 0o644)
            os.fsync(out.fileno())
            os.replace(temp, CONFIG)
        finally:
            temp.unlink(missing_ok=True)


def load(ite):
    data = checked(CONFIG)
    version, uid, *args = data.removesuffix("\n").split(" ")
    if (version != "v1" or not data.endswith("\n") or not uid.isdecimal()
            or int(uid) <= 0 or not checked(ACCOUNT).startswith(uid + ":")):
        raise ValueError("invalid keyboard account or version")
    validate(args, ite)
    return args


def supply(timer, battery):
    source = AC.read_text().strip()
    setting = timer.read_text().strip()
    if source not in ("0", "1") or setting not in ("on", "off"):
        raise ValueError("unknown power or keyboard timer state")
    if (source == "1" and setting == "on") or (source == "0" and battery == "1"):
        return source
    return None


def apply(ite, bar):
    args = load(ite)
    battery, command = args[0], args[1:]
    # Wait only for device discovery. Never retry a write or a lost reply.
    for attempt in range(16):
        try:
            timer = bar["attribute"]().with_name("xmg_keyboard_keepawake")
            source = supply(timer, battery)
            if source is None:
                print("Keyboard left to firmware on this power source")
                return
            fd = ite["open_lights"]()
            break
        except (OSError, RuntimeError, ValueError):
            if attempt == 15:
                raise
            time.sleep(0.1)
    try:
        off = command == ["level", "0"]
        state = ite["operate"](fd, ["boot-read"])
        if load(ite) != args or supply(timer, battery) != source:
            raise RuntimeError("keyboard settings or power changed")
        if off:
            if state[1] != 1 and state[4] > 0:
                ite["apply_checked"](fd, state, ["off"])
            if timer.read_text().strip() == "on":
                timer.with_name("xmg_keyboard_hint").write_text("dark\n")
        elif command[0] != "level" or state[1] in (0, 1) or state[4] != int(command[1]):
            ite["apply_checked"](fd, state, command)
        print("Keyboard startup confirmed on", "AC" if source == "1" else "battery")
    finally:
        os.close(fd)


def main(args):
    if os.geteuid() != 0 or not runpy.run_path(str(ROOT / "e20-profile"))["authorized"]():
        return 2
    with (ROOT / "e20-keyboard").open("rb") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        save(args)
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main(sys.argv[1:]))
    except (OSError, ValueError, RuntimeError) as error:
        print(error, file=sys.stderr)
        sys.exit(6)
