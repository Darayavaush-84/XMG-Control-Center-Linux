#!/usr/bin/python3 -ISB
"""Admin-managed boot settings. Never read a user's home as root."""
import fcntl
import os
from pathlib import Path
import runpy
import stat
import subprocess
import sys
import tempfile
import time

ROOT = Path("/usr/lib/xmg-control-center")
CONFIG = Path("/etc/xmg-e20-boot.conf")
UNIT = "xmg-e20-boot.service"
PROFILES = ("balanced", "enthusiast", "overboost")


def parse(raw, levels):
    if not raw.endswith("\n"):
        raise ValueError("incomplete boot settings")
    version, mode, limit = raw[:-1].split(" ")
    if version != "v1" or mode not in (*PROFILES, "keep") or limit not in (*levels, "keep"):
        raise ValueError("invalid boot settings")
    if mode == limit == "keep":
        raise ValueError("no selection")
    return mode, limit


def load(levels):
    st = CONFIG.lstat()
    if not stat.S_ISREG(st.st_mode) or st.st_uid or st.st_mode & 0o022 or st.st_size > 64:
        raise ValueError("untrusted boot settings")
    return parse(CONFIG.read_text(encoding="ascii"), levels)


def systemctl(action):
    subprocess.run(["/usr/bin/systemctl", action, UNIT], check=True, env={}, timeout=25)


def save(mode, limit, turbo):
    data = f"v1 {mode} {limit}\n"
    if parse(data, turbo["LEVELS"]) != (mode, limit):
        raise ValueError("invalid arguments")
    turbo["check_machine"]()
    if mode != "keep" and not (ROOT / "e20-control").is_file():
        raise ValueError("E20 driver helper missing")
    if limit != "keep":
        turbo["policies"]()
    with tempfile.NamedTemporaryFile(dir=CONFIG.parent, delete=False) as out:
        temp = Path(out.name)
        try:
            out.write(data.encode("ascii"))
            out.flush()
            os.fchmod(out.fileno(), 0o644)
            os.fsync(out.fileno())
            systemctl("enable")
            os.replace(temp, CONFIG)
        finally:
            temp.unlink(missing_ok=True)


def profile(control, mode):
    if not control["online"]():
        print("On battery, keeping the firmware profile")
        return True
    node = control["device"]()
    state = control["read"](node / "xmg_status").split()
    if len(state) != 3 or state[0] not in PROFILES:
        raise ValueError("invalid controller state")
    if state[1:] != ["auto", "rw"]:
        raise RuntimeError("fan or controller busy")
    if control["limits"]() != control["PROFILES"][state[0]]:
        return False
    if state[0] != "balanced":
        print("Preserving existing hardware profile", state[0])
        return True
    if mode != state[0]:
        with (ROOT / "e20-control").open("rb") as lock:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            try:
                result = control["apply"](mode, state[0])
            except (OSError, ValueError) as error:
                # A write may have happened already. Do not retry it.
                raise RuntimeError("unconfirmed hardware profile") from error
        if result:
            raise RuntimeError(f"profile change failed ({result})")
    print("Hardware profile", mode)
    return True


def restore(turbo, mode, limit):
    turbo["check_machine"]()
    end = time.monotonic() + 90
    pending_cpu, pending_ec = limit != "keep", mode != "keep"
    control = None
    while time.monotonic() < end:
        if load(turbo["LEVELS"]) != (mode, limit):
            raise RuntimeError("boot settings changed")
        if pending_cpu:
            try:
                turbo["policies"]()
            except FileNotFoundError:
                pass
            else:
                turbo["apply"](limit)
                pending_cpu = False
                print("CPU limit (MHz)", limit, flush=True)
        if pending_ec and not pending_cpu:
            try:
                if control is None:
                    control = runpy.run_path(str(ROOT / "e20-control"))
                pending_ec = not profile(control, mode)
            except (OSError, ValueError):
                # Before EC initialization the read may return EPROTO.
                pass
        if not pending_cpu and not pending_ec:
            return
        time.sleep(1)
    raise RuntimeError("timeout waiting for CPU or E20 controller")


def main(args):
    if os.geteuid() != 0:
        return 2
    if args == ["disable"]:
        systemctl("disable")
        CONFIG.unlink(missing_ok=True)
        return 0
    turbo = runpy.run_path(str(ROOT / "e20-turbo"))
    if args == ["keyboard"]:
        turbo["check_machine"]()
        keyboard = runpy.run_path(str(ROOT / "e20-keyboard"))
        keyboard["apply"](runpy.run_path(str(ROOT / "ite-lights.py")),
                          runpy.run_path(str(ROOT / "e20-lightbar")))
    elif args == ["apply"]:
        restore(turbo, *load(turbo["LEVELS"]))
    elif len(args) == 3 and args[0] == "save":
        save(args[1], args[2], turbo)
    else:
        return 2
    return 0


if __name__ == "__main__":
    try:
        with (ROOT / "e20-boot").open("rb") as lock:
            if sys.argv[1:] != ["apply"]:
                fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            sys.exit(main(sys.argv[1:]))
    except (OSError, ValueError, RuntimeError, subprocess.SubprocessError) as error:
        print(error, file=sys.stderr)
        sys.exit(6)
