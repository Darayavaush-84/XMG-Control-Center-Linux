"""Compare the disposable builder's packages with Arch security advisories."""

import json
import re
import subprocess


TRACKER = "https://security.archlinux.org/issues/all.json"


def check(groups, installed, vercmp):
    """Return blockers and notices without exporting the builder's inventory."""
    if not isinstance(groups, list) or not groups or not installed:
        raise ValueError("Missing Arch advisories or installed packages")
    blockers, notices = [], []
    for group in groups:
        name, packages, status = group["name"], group["packages"], group["status"]
        affected, fixed = group["affected"], group["fixed"]
        if not (re.fullmatch(r"AVG-[0-9]+", name)
                and isinstance(packages, list) and packages
                and all(isinstance(p, str) and p for p in packages)
                and status in {"Fixed", "Vulnerable", "Unknown", "Not affected"}
                and isinstance(affected, str) and affected
                and (fixed is None or isinstance(fixed, str) and fixed)
                and (status != "Fixed" or fixed)):
            raise ValueError("Unexpected Arch advisory format")
        if status == "Not affected":
            continue
        for package in packages:
            if package not in installed:
                continue
            current = installed[package]
            record = f"{package} {current} https://security.archlinux.org/{name}"
            if fixed:
                if vercmp(current, fixed) < 0:
                    blockers.append(record + f" (fixed in {fixed})")
            elif status == "Vulnerable" and vercmp(current, affected) == 0:
                blockers.append(record + " (listed affected version)")
            else:
                # A missing fix field does not prove that a later version is affected.
                notices.append(record + " (no fixed version listed)")
    return blockers, notices


def main():
    import pyalpm

    raw = subprocess.check_output([
        "curl", "--fail", "--silent", "--show-error", "--retry", "2",
        "--proto", "=https", "--location", "--max-redirs", "3",
        "--max-time", "60", "--max-filesize", "16777216", TRACKER,
    ])
    try:
        groups = json.loads(raw)
    except ValueError as exc:
        raise SystemExit("Invalid response from the Arch Security Tracker.") from exc
    handle = pyalpm.Handle("/", "/var/lib/pacman")
    installed = {pkg.name: pkg.version for pkg in handle.get_localdb().pkgcache}
    blockers, notices = check(groups, installed, pyalpm.vercmp)
    print(f"Checked {len(installed)} build packages against {len(groups)} Arch advisory groups.")
    if notices:
        print(f"::warning::{len(notices)} Arch matches need review. See the build log for versions and advisories.")
        for item in notices:
            print(f"Review {item}")
    for item in blockers:
        print(f"::error::Arch advisory for {item}")
    if blockers:
        raise SystemExit("Resolve the Arch package findings before building.")


if __name__ == "__main__":
    main()
