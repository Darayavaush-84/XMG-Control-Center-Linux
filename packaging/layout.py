"""Shared payload definition for makepkg and the source installer."""
from pathlib import Path
import hashlib
import json
import os
import pwd
import shutil
import stat
import subprocess
import sys

DRIVER_VERSION = "0.4.0"
# Explicit source list shared by DKMS, both installers and the source archive.
# A local Kbuild (including generated *.mod.c) must never change this list.
MODULE_FILES = (
    "COPYING", "Kbuild", "build-module.sh", "dkms.conf",
    "core.c", "transport.c", "profiles.c", "sensors.c", "diagnostics.c",
    "fans.c", "keyboard.c", "lightbar.c", "power.c",
    "e20.h", "controls.h", "wmi_transport.h", "profile_logic.h", "sample.h",
    "curves.h", "keyboard_logic.h", "bar_effect.h", "bar_logic.h", "telemetry.h",
)
MODULE = f"xmg-e20/{DRIVER_VERSION}"
USER = Path("/etc/xmg-e20.user")
MANIFEST = Path("/var/lib/xmg-control-center/installed.json")
ROOT = Path(__file__).resolve().parents[1]


def payload(driver):
    if not driver:
        return {
            "/usr/lib/xmg-control-center/e20-keyboard": ("driver/e20_keyboard.py", 0o755),
            "/usr/lib/xmg-control-center/ite-lights.py": ("src/ite_lights.py", 0o644),
            "/usr/share/polkit-1/actions/local.xmg.e20.keyboard.policy": ("driver/local.xmg.e20.keyboard.policy", 0o644),
            "/usr/lib/systemd/system/xmg-e20-keyboard.service": ("packaging/xmg-e20-keyboard.service", 0o644),
            "/usr/lib/systemd/system/graphical.target.d/xmg-e20-keyboard.conf": ("packaging/xmg-e20-keyboard.conf", 0o644),
            "/usr/lib/xmg-control-center/e20-turbo": ("driver/e20_turbo.py", 0o755),
            "/usr/lib/xmg-control-center/e20-boot": ("driver/e20_boot.py", 0o755),
            "/usr/share/polkit-1/actions/local.xmg.e20.turbo.policy": ("driver/local.xmg.e20.turbo.policy", 0o644),
            "/usr/lib/systemd/system/xmg-e20-boot.service": ("packaging/xmg-e20-boot.service", 0o644),
            "/usr/bin/xmg-control-center": ("target/release/xmg-control-center", 0o755),
            "/usr/bin/xmg-profile-osd": ("target/osd/xmg-profile-osd", 0o755),
            "/usr/share/applications/xmg-control-center.desktop": ("xmg-control-center.desktop", 0o644),
            "/usr/share/applications/xmg-profile-osd.desktop": ("osd/xmg-profile-osd-id.desktop", 0o644),
            "/etc/xdg/autostart/xmg-control-center-tray.desktop": ("xmg-control-center-tray.desktop", 0o644),
            "/etc/xdg/autostart/xmg-control-center-restore.desktop": ("xmg-control-center-restore.desktop", 0o644),
            "/etc/xdg/autostart/xmg-profile-osd.desktop": ("osd/xmg-profile-osd.desktop", 0o644),
            "/usr/share/icons/hicolor/scalable/apps/xmg-control-center.svg": ("xmg-control-center.svg", 0o644),
            "/usr/lib/udev/rules.d/70-xmg-control-center-rgb.rules": ("70-xmg-control-center-rgb.rules", 0o644),
            "/usr/share/licenses/xmg-control-center/OFL-IBMPlexSans.txt": ("ui/fonts/OFL-IBMPlexSans.txt", 0o644),
            "/usr/share/licenses/xmg-control-center/OFL-Sora.txt": ("ui/fonts/OFL-Sora.txt", 0o644),
            "/usr/share/licenses/xmg-control-center/NOTICE": ("NOTICE", 0o644),
            **{f"/usr/share/doc/xmg-control-center/{name}": (name, 0o644) for name in (
                "README.md", "driver/README.md", "osd/README.md", "CHANGELOG.md", "INSTALL.md",
                "NOTICE", "LICENSE", "THIRD_PARTY.txt", "GUIDE.md", "LICENSES/CC-BY-SA-4.0.txt",
                "LICENSES/GPL-2.0-only.txt", "docs/images/overview.png", "docs/images/performance.png",
                "docs/images/energy.png", "docs/images/lighting.png", "docs/images/editor.png",
                "docs/images/settings.png",
            )},
        }
    files = {
        "/usr/lib/modules-load.d/xmg-e20.conf": ("packaging/load.conf", 0o644),
        "/usr/lib/modprobe.d/xmg-e20.conf": ("packaging/controls.conf", 0o644),
        "/usr/share/doc/xmg-e20-dkms/LICENSE": ("LICENSE", 0o644),
        "/usr/share/doc/xmg-e20-dkms/NOTICE": ("NOTICE", 0o644),
        "/usr/share/doc/xmg-e20-dkms/CC-BY-SA-4.0.txt": ("LICENSES/CC-BY-SA-4.0.txt", 0o644),
        "/usr/share/doc/xmg-e20-dkms/README.md": ("driver/README.md", 0o644),
    }
    for kind in ("control", "profile", "lightbar", "advanced"):
        files[f"/usr/lib/xmg-control-center/e20-{kind}"] = (f"driver/e20_{kind}.py", 0o755)
    for kind in ("profile", "lightbar"):
        name = f"local.xmg.e20.{kind}.policy"
        files["/usr/share/polkit-1/actions/" + name] = ("driver/" + name, 0o644)
    for name in MODULE_FILES:
        files[f"/usr/src/xmg-e20-{DRIVER_VERSION}/{name}"] = ("driver/e20/" + name, 0o755 if name.endswith(".sh") else 0o644)
    return files


def copy_files(base, files, created):
    for dst, (src, mode) in files.items():
        path = base / dst.lstrip("/")
        path.parent.mkdir(parents=True, exist_ok=True)
        with (ROOT / src).open("rb") as source, path.open("xb") as target:
            created.append(path)
            shutil.copyfileobj(source, target)
            os.fchmod(target.fileno(), mode)


def fingerprint(path):
    if not stat.S_ISREG(path.lstat().st_mode):
        raise ValueError(f"Unexpected file: {path}")
    return hashlib.sha256(path.read_bytes()).hexdigest()


def write_new(path, data, created):
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("x", encoding="utf-8") as f:
        created.append(path)
        f.write(data)
        os.fchmod(f.fileno(), 0o644)


def grant(created):
    uid = int(os.environ["SUDO_UID"])
    if uid <= 0:
        raise ValueError("Run as a normal user via sudo")
    write_new(USER, f"{uid}:{pwd.getpwuid(uid).pw_name}\n", created)


def dkms(action):
    subprocess.run(["dkms", action, MODULE, *(["--all"] if action == "remove" else [])], check=True)


def module_sources():
    # Source installation only. DKMS uses these files even during rollback.
    return {dst: item for dst, item in payload(True).items() if item[0].startswith("driver/e20/")}


def record(driver, created, *, recovery=False):
    data = {"driver": driver, "files": {str(p): fingerprint(p) for p in created}}
    if recovery:
        data["dkms_cleanup"] = True
    write_new(MANIFEST, json.dumps(data, indent=2), created)


def install(driver):
    files = payload(False)
    sources = {}
    if driver:
        files.update(payload(True))
        sources = module_sources()
    if (os.path.lexists(MANIFEST) or (driver and os.path.lexists(USER))
            or any(os.path.lexists(f) for f in files)):
        raise FileExistsError("Previous installation detected")
    created = []
    registered = False
    try:
        if driver:
            copy_files(Path("/"), sources, created)
            dkms("add")
            registered = True
            dkms("install")
        # No autostart, permissions or helpers before DKMS has succeeded.
        copy_files(Path("/"), {k: v for k, v in files.items() if k not in sources}, created)
        if driver:
            grant(created)
        record(driver, created)
    except BaseException:
        for path in reversed(created):
            if str(path) not in sources:
                path.unlink(missing_ok=True)
        module_files = [p for p in created if str(p) in sources]
        if registered:
            try:
                dkms("remove")
            except BaseException as error:
                # Leave only the sources DKMS needs. A later --remove must
                # verify them just like an ordinary completed installation.
                record(True, module_files, recovery=True)
                raise RuntimeError(
                    "DKMS cleanup failed. Fix the DKMS error, then retry ./install.sh --remove."
                ) from error
        for path in reversed(module_files):
            path.unlink(missing_ok=True)
        raise


def uninstall():
    data = json.loads(MANIFEST.read_text())
    if data.get("dkms_cleanup") is True and data["driver"] is True:
        known = set(module_sources())
    else:
        known = set(payload(False))
        if data["driver"]:
            known.update(payload(True))
            known.add(str(USER))
    if set(data["files"]) != known:
        raise ValueError("Unexpected installation manifest")
    paths = [Path(p) for p in data["files"]]
    for path in paths:
        if fingerprint(path) != data["files"][str(path)]:
            raise ValueError(f"Modified file, stopping: {path}")
    if data["driver"]:
        dkms("remove")
    for path in reversed(paths):
        path.unlink()
    MANIFEST.unlink()
    for folder in (MANIFEST.parent, Path(f"/usr/src/xmg-e20-{DRIVER_VERSION}"),
                   Path("/usr/lib/xmg-control-center"), Path("/usr/share/doc/xmg-control-center/driver"),
                   Path("/usr/share/doc/xmg-control-center/docs/images"),
                   Path("/usr/share/doc/xmg-control-center/docs"),
                   Path("/usr/share/doc/xmg-control-center/LICENSES"),
                   Path("/usr/share/doc/xmg-control-center/osd"), Path("/usr/share/doc/xmg-control-center"),
                   Path("/usr/share/doc/xmg-e20-dkms"), Path("/usr/share/licenses/xmg-control-center")):
        if any(folder in p.parents for p in paths + [MANIFEST]):
            try:
                folder.rmdir()
            except OSError:
                pass


if __name__ == "__main__":
    os.umask(0o022)
    args = sys.argv[1:]
    if args == ["module-files"]:
        print(*(src for src, _ in module_sources().values()), sep="\n")
        sys.exit(0)
    if args == ["module-version"]:
        print(DRIVER_VERSION)
        sys.exit(0)
    if args in (["list", "0"], ["list", "1"]):
        print(*payload(False), sep="\n")
        if args[1] == "1":
            print(*payload(True), sep="\n")
        sys.exit(0)
    if len(args) == 3 and args[0] == "stage" and args[1] in ("app", "driver"):
        dest = Path(args[2]).resolve()
        if dest == Path("/"):
            sys.exit("Use an empty staging directory")
        copy_files(dest, payload(args[1] == "driver"), [])
    elif os.geteuid() != 0:
        sys.exit("Use install.sh")
    elif args == ["grant"]:
        grant([])
    elif args == ["remove"]:
        uninstall()
    elif args in (["install"], ["install", "--driver"]):
        install(len(args) == 2)
    else:
        sys.exit("Invalid arguments")
