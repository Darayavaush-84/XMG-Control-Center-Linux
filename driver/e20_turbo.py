#!/usr/bin/python3 -ISB
"""Bounded frequency ceilings on the verified E20. No MSR or EC writes."""
import fcntl
import os
from pathlib import Path
import runpy
import sys
import time

ROOT = Path("/usr/lib/xmg-control-center")
CPU = Path("/sys/devices/system/cpu")
DMI = Path("/sys/class/dmi/id")
LEVELS = ("4000", "4200", "4500", "4700", "4900", "5100")


def read(path):
    return path.read_text(encoding="ascii").strip()


def check_machine():
    identity = {"sys_vendor": "SchenkerTechnologiesGmbH", "board_vendor": "NB02",
                "product_name": "XMG NEO (CML/E20)", "board_name": "GMxMPxW",
                "bios_version": "N.1.06", "ec_firmware_release": "1.18"}
    if not all(read(DMI / k) == v for k, v in identity.items()):
        raise ValueError("unsupported machine")
    if "i7-10875H " not in read(Path("/proc/cpuinfo")):
        raise ValueError("unsupported CPU")


def policies():
    if (read(CPU / "online") != "0-15" or read(CPU / "intel_pstate/status") != "active"
            or read(CPU / "intel_pstate/no_turbo") != "0"):
        raise ValueError("CPU policies unavailable")
    paths = []
    for i in range(16):
        policy = CPU / "cpufreq" / f"policy{i}"
        if (read(policy / "scaling_driver") != "intel_pstate"
                or read(policy / "cpuinfo_max_freq") != "5100000"
                or int(read(policy / "scaling_min_freq")) > 4000000):
            raise ValueError("incompatible CPU policy")
        paths.append(policy / "scaling_max_freq")
    return paths


def write(path, value):
    data = (value + "\n").encode("ascii")
    fd = os.open(path, os.O_WRONLY | os.O_CLOEXEC | os.O_NOFOLLOW)
    try:
        if os.write(fd, data) != len(data):
            raise OSError("short write")
    finally:
        os.close(fd)


def confirm(paths, expected, previous):
    """Wait for cpufreq to publish the new limits, including after rollback."""
    deadline = time.monotonic() + 1
    matched = False
    while True:
        values = {read(p) for p in paths}
        if values - {expected, previous}:
            raise OSError("concurrent change")
        # Confirm with two complete snapshots, separated by a scheduling delay.
        if matched and values == {expected}:
            return
        if time.monotonic() >= deadline:
            raise OSError("unconfirmed frequency")
        matched = values == {expected}
        time.sleep(0.01)


def change(paths, target, previous):
    if target not in LEVELS or previous not in LEVELS or len(paths) != 16:
        raise ValueError("invalid ceiling")
    old, new = previous + "000", target + "000"
    if any(read(p) != old for p in paths):
        raise ValueError("CPU limits changed")
    if new == old:
        return
    touched = []
    try:
        for path in paths:
            if read(path) != old:
                raise OSError("concurrent change")
            touched.append(path)
            write(path, new)
        confirm(paths, new, old)
    except (OSError, ValueError):
        reset_failed = False
        for path in reversed(touched):
            try:
                # The old value can still be visible while the request is
                # pending. Supersede it, but leave unrelated values alone.
                if read(path) in (old, new):
                    write(path, old)
            except (OSError, ValueError):
                reset_failed = True
        try:
            confirm(paths, old, new)
        except (OSError, ValueError) as error:
            raise OSError("rollback not confirmed") from error
        if reset_failed:
            raise OSError("rollback not confirmed")
        raise


def apply(target, previous=None):
    check_machine()
    with (ROOT / "e20-turbo").open("rb") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        paths = policies()
        if previous is None:
            current = read(paths[0])
            if current not in ("5100000", target + "000"):
                raise ValueError("refusing to override another limit at boot")
            previous = current[:-3]
        change(paths, target, previous)


def main(args):
    if os.geteuid() != 0 or len(args) != 2 or any(a not in LEVELS for a in args):
        return 2
    # Reuse the installed driver's root-owned account check.
    if not runpy.run_path(str(ROOT / "e20-profile"))["authorized"]():
        return 2
    apply(*args)
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main(sys.argv[1:]))
    except (OSError, ValueError) as error:
        print(error, file=sys.stderr)
        sys.exit(6)
