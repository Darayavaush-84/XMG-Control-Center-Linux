"""Verify isolated outputs against the checked-out sources before signing."""

import hashlib
import io
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tarfile


def require(condition, reason):
    if not condition:
        raise SystemExit(reason)


def digest(blob):
    return hashlib.sha256(blob).hexdigest()


def contents(blob, prefix=""):
    files = {}
    with tarfile.open(fileobj=io.BytesIO(blob), mode="r:*") as archive:
        for entry in archive:
            require(entry.isdir() or entry.isfile(), "Unexpected archive member")
            if entry.isdir():
                continue
            name = entry.name.removeprefix(prefix)
            require(entry.name.startswith(prefix) and name not in files, "Unexpected archive path")
            files[name] = archive.extractfile(entry).read()
    return files


def verify_package(data, expected):
    unpacked = subprocess.check_output(["zstd", "-qdc"], input=data)
    files = contents(unpacked)
    info = files[".BUILDINFO"].splitlines()
    require(b"format = 2" in info and not any(
        line.partition(b"=")[0].strip() == b"installed" for line in info
    ), "Unexpected BUILDINFO format or host inventory")
    metadata = files[".PKGINFO"].splitlines()
    for key, value in expected.items():
        require(f"{key} = {value}".encode() in metadata, "Unexpected Arch package metadata")


def main(version, tag_commit):
    require(re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version), "Invalid version")
    require(re.fullmatch(r"[0-9a-f]{40}", tag_commit), "Invalid tag commit")
    template = Path("packaging/PKGBUILD.in").read_bytes()
    revision = re.search(rb"^pkgrel=([1-9][0-9]*)$", template, re.M)[1].decode()
    build = f"{version}-{revision}"
    driver_template = Path("packaging/PKGBUILD-dkms.in").read_text()
    driver_version = re.search(r"^pkgver=([0-9]+\.[0-9]+\.[0-9]+)$", driver_template, re.M)[1]
    driver_revision = re.search(r"^pkgrel=([1-9][0-9]*)$", driver_template, re.M)[1]
    driver_build = f"{driver_version}-{driver_revision}"
    dist = Path("dist") / build
    base = "xmg-neo-e20-control-center"
    name = f"{base}-{version}"
    source = name + "-source.tar.gz"
    bundle = name + "-arch-x86_64.tar.gz"
    run = f"xmg-{version}.run"
    files = {f: (dist / f).read_bytes() for f in (
        source, bundle, "PKGBUILD", "SHA256SUMS", run, run + ".sha256"
    )}
    files["setup.sh"] = Path("setup.sh").read_bytes()
    tracked = set(subprocess.check_output(["git", "ls-files"], text=True).splitlines())
    sources = contents(files[source], name + "/")
    require(sources.keys() == tracked, "Source archive does not match the tracked files")
    for path in tracked:
        require(sources[path] == Path(path).read_bytes(), f"Source mismatch: {path}")
    require(files["PKGBUILD"] == template.replace(b"@VERSION@", version.encode()).replace(
        b"@SHA256@", digest(files[source]).encode()), "Unexpected PKGBUILD")
    manifest = "".join(f"{digest(files[f])}  {f}\n" for f in (bundle, source, "PKGBUILD"))
    require(files["SHA256SUMS"] == manifest.encode(), "Unexpected release manifest")
    payload = contents(files[bundle], bundle.removesuffix(".tar.gz") + "/")
    require(payload["setup.sh"] == files["setup.sh"], "Setup script mismatch")
    inner = []
    for package, target in (("xmg-e20-dkms", driver_build), (base, build)):
        filename = f"{package}-{target}-x86_64.pkg.tar.zst"
        verify_package(payload[filename], {"pkgname": package, "pkgver": target, "arch": "x86_64"})
        inner.append(f"{digest(payload[filename])}  ./{filename}\n")
    for item in ("packaging/layout.py", "setup.sh", "install.sh", "diagnose.py"):
        inner.append(f"{digest(payload[item])}  {item}\n")
        expected = sources[item]
        if item == "install.sh":
            expected = expected.replace(b"@PACKAGE_RELEASE@", build.encode())
            expected = expected.replace(b"@DRIVER_RELEASE@", driver_build.encode())
        require(payload[item] == expected, f"Bundle mismatch: {item}")
    require(payload["packages.sha256"] == "".join(inner).encode(), "Unexpected package manifest")
    header = sources["packaging/standalone.in"].replace(b"@VERSION@", version.encode())
    header = header.replace(b"@SHA256@", digest(files[bundle]).encode())
    require(files[run] == header + files[bundle], "Installer does not wrap this exact bundle")
    require(files[run + ".sha256"] == f"{digest(files[run])}  {run}\n".encode(), "Installer checksum mismatch")
    image = re.search(rb"^image=(\S+@sha256:[0-9a-f]{64})$", sources["packaging/arch-build.sh"], re.M)[1]
    record = {
        "version": version,
        "package_release": build,
        "driver_package_release": driver_build,
        "repository": os.environ["GITHUB_REPOSITORY"],
        "tag_commit": tag_commit,
        "packaging_commit": os.environ["GITHUB_SHA"],
        "workflow_run": os.environ["GITHUB_RUN_ID"],
        "workflow_attempt": os.environ["GITHUB_RUN_ATTEMPT"],
        "arch_image": image.decode(),
        "sha256": {f: digest(data) for f, data in files.items()},
    }
    output = Path("release")
    output.mkdir()
    for f, data in files.items():
        (output / f).write_bytes(data)
    (output / "BUILD-PROVENANCE.json").write_text(json.dumps(record, sort_keys=True, indent=2) + "\n")
    print(f"Verified {len(tracked)} source files, both packages, setup and installer for {build}")


if __name__ == "__main__":
    main(*sys.argv[1:])
