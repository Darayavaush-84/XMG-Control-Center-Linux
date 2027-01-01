"""Unprivileged release verification and explicit native package upgrades."""
import hashlib
import hmac
import json
import os
from pathlib import Path
import re
import subprocess
import shutil
import tarfile
import sys
import tempfile

REPO = "Darayavaush-84/XMG-Control-Center-Linux"
LATEST = f"https://api.github.com/repos/{REPO}/releases/latest"
BASE = "xmg-neo-e20-control-center"
LIMIT = 128 * 1024 * 1024
VERSION = r"(?:0|[1-9][0-9]{0,8})(?:\.(?:0|[1-9][0-9]{0,8})){2}"


class Failure(Exception):
    pass


def version(text):
    if not isinstance(text, str) or not re.fullmatch(VERSION, text):
        raise Failure("invalid")
    return tuple(map(int, text.split(".")))


def names(v):
    version(v)
    return {"arch": f"{BASE}-{v}-arch-x86_64.tar.gz", "source": f"{BASE}-{v}-source.tar.gz"}


def fetch(url, dest, limit):
    # No shell, personal curl configuration, API tokens or plaintext redirects.
    args = ["/usr/bin/curl", "-q", "--silent", "--proto", "=https",
            "--connect-timeout", "6", "--max-time", "75" if limit == LIMIT else "12",
            "--max-filesize", str(limit), "--user-agent", "XMG-Control-Center-Linux",
            "--output", str(dest), "--write-out", "%{http_code}"]
    if url == LATEST:
        args += ["--header", "Accept: application/vnd.github+json"]
    else:
        args += ["--location", "--max-redirs", "3", "--proto-redir", "=https"]
    result = subprocess.run([*args, url], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                            stdin=subprocess.DEVNULL, timeout=80)
    if result.returncode:
        raise Failure("invalid" if result.returncode == 63 else "offline")
    if result.stdout == b"404":
        raise Failure("missing" if url == LATEST else "invalid")
    if result.stdout in (b"403", b"429"):
        raise Failure("limited")
    if result.stdout != b"200":
        raise Failure("offline")
    if not dest.is_file() or not 0 < dest.stat().st_size <= limit:
        raise Failure("invalid")


def verify(directory, v):
    version(v)
    manifest = directory / "SHA256SUMS"
    bundle = directory / "SHA256SUMS.sigstore.json"
    identity = f"https://github.com/{REPO}/.github/workflows/release.yml@refs/tags/v{v}"
    # Exact workflow identity and tag, not a wildcard for all GitHub users.
    # Keep cosign's certificate, timestamp and transparency log checks enabled.
    try:
        result = subprocess.run(
            ["/usr/bin/cosign", "verify-blob", "--bundle", str(bundle),
             "--certificate-identity", identity, "--certificate-oidc-issuer",
             "https://token.actions.githubusercontent.com", str(manifest)],
            env={"HOME": str(Path.home()), "PATH": "/usr/bin:/bin"},
            stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL, timeout=30)
    except FileNotFoundError:
        raise Failure("tools") from None
    if result.returncode:
        raise Failure("invalid")
    # Bind the signature to this project, both artifact names and the exact tag.
    expected = {*names(v).values(), "PKGBUILD"}
    hashes = {}
    for line in manifest.read_bytes().splitlines():
        match = re.fullmatch(rb"([0-9a-f]{64})  ([a-zA-Z0-9._-]+)", line)
        if not match:
            raise Failure("invalid")
        filename = match[2].decode("ascii")
        if filename in hashes or filename not in expected:
            raise Failure("invalid")
        hashes[filename] = match[1].decode("ascii")
    if hashes.keys() != expected:
        raise Failure("invalid")
    return hashes


def check(current):
    with tempfile.TemporaryDirectory() as work:
        root = Path(work)
        meta = root / "latest.json"
        fetch(LATEST, meta, 1024 * 1024)
        try:
            release = json.loads(meta.read_bytes())
        except (ValueError, RecursionError):
            raise Failure("invalid") from None
        if (not isinstance(release, dict) or release.get("draft") is not False
                or release.get("prerelease") is not False):
            raise Failure("invalid")
        tag = release.get("tag_name")
        if not isinstance(tag, str) or not tag.startswith("v"):
            raise Failure("invalid")
        v = tag[1:]
        if version(v) < version(current):
            raise Failure("older")
        if v == current:
            return v, {}
        url = f"https://github.com/{REPO}/releases/download/{tag}/"
        for filename, limit in (("SHA256SUMS", 4096), ("SHA256SUMS.sigstore.json", 262144)):
            fetch(url + filename, root / filename, limit)
        hashes = verify(root, v)
        return v, {k: hashes[n] for k, n in names(v).items()}


def verified_archive(current, v, kind, expected, part, *, installing=False):
    if (version(v) <= version(current) or kind not in ("arch", "source")
            or not re.fullmatch("[0-9a-f]{64}", expected)):
        raise Failure("invalid")
    fetch(f"https://github.com/{REPO}/releases/download/v{v}/{names(v)[kind]}", part, LIMIT)
    if installing:
        progress("verify")
    with part.open("rb") as stream:
        actual = hashlib.file_digest(stream, "sha256").hexdigest()
    if not hmac.compare_digest(actual, expected):
        raise Failure("invalid")


def download(current, v, kind, expected, directory):
    if (version(v) <= version(current) or kind not in ("arch", "source")
            or not re.fullmatch("[0-9a-f]{64}", expected)):
        raise Failure("invalid")
    filename = names(v)[kind]
    directory.mkdir(mode=0o700, parents=True, exist_ok=True)
    dest = directory / filename
    # Stage on the same filesystem. Never overwrite an existing file or
    # extract, execute or open the received archive automatically.
    with tempfile.TemporaryDirectory(dir=directory) as work:
        part = Path(work) / "download"
        verified_archive(current, v, kind, expected, part)
        try:
            os.link(part, dest)
        except FileExistsError:
            raise Failure("exists") from None


DRIVER = "xmg-e20-dkms"
PACMAN = "/usr/bin/pacman"


def query(*args):
    result = subprocess.run([PACMAN, *args], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                            stdin=subprocess.DEVNULL, text=True, timeout=20)
    if result.returncode:
        raise Failure("manual")
    return result.stdout.strip()


def installed(current):
    # Only update a pacman-owned app. Preserve an app-only installation.
    if query("-Qoq", "/usr/bin/xmg-control-center") != BASE:
        raise Failure("manual")
    packages = {}
    for name in (BASE, DRIVER):
        try:
            line = query("-Q", name)
        except Failure:
            if name == DRIVER:
                continue
            raise
        package, _, value = line.partition(" ")
        if package != name or not value:
            raise Failure("manual")
        packages[name] = value
    if packages.get(BASE, "").partition("-")[0] != current:
        raise Failure("manual")
    return packages


def native(current):
    try:
        return bool(installed(current))
    except (Failure, OSError, subprocess.SubprocessError):
        return False


def unpack_packages(archive, directory, v, packages):
    # Read regular members into fixed local files. Never execute the downloaded shell scripts.
    folder = names(v)["arch"].removesuffix(".tar.gz")
    paths = {}
    targets = {}
    with tarfile.open(archive, "r:gz") as bundle:
        for member in bundle:
            for name in packages:
                prefix = f"{folder}/{name}-"
                if not member.name.startswith(prefix):
                    continue
                suffix = member.name[len(prefix):]
                match = re.fullmatch(rf"({VERSION})-([1-9][0-9]{{0,8}})-x86_64\.pkg\.tar\.zst", suffix)
                if (not match or not member.isfile() or not 0 < member.size <= LIMIT
                        or name in paths or (name == BASE and match[1] != v)):
                    raise Failure("invalid")
                targets[name] = f"{match[1]}-{match[2]}"
                target = directory / f"{name}-{suffix}"
                with bundle.extractfile(member) as source, target.open("xb") as dest:
                    shutil.copyfileobj(source, dest)
                paths[name] = target
    if paths.keys() != packages.keys():
        raise Failure("invalid")
    return paths, targets


def package_release(value):
    upstream, _, release = value.partition("-")
    if not re.fullmatch(r"[1-9][0-9]{0,8}", release):
        raise Failure("manual")
    return (*version(upstream), int(release))


def module_version(path):
    listed = query("-Qqlp", str(path)).splitlines()
    versions = [m[1] for line in listed if
                (m := re.fullmatch(r"/usr/src/xmg-e20-([0-9.]+)/dkms\.conf", line))]
    if len(versions) != 1:
        raise Failure("invalid")
    version(versions[0])
    return versions[0]


def modules_ready(expected):
    kernels = list(Path("/usr/lib/modules").glob("*/pkgbase"))
    if not kernels:
        return False
    for kernel in kernels:
        name = kernel.parent.name
        options = dict(capture_output=True, text=True, timeout=20,
                       env={"LC_ALL": "C", "PATH": "/usr/bin:/bin"})
        try:
            status = subprocess.run(["/usr/bin/dkms", "status", "-m", "xmg-e20", "-k",
                                     name, "-v", expected], **options)
            disk = subprocess.run(["/usr/bin/modinfo", "-k", name, "-F", "version", "xmg_e20"],
                                  **options)
        except (OSError, subprocess.SubprocessError):
            return False
        if (status.returncode or disk.returncode or disk.stdout.strip() != expected or
                status.stdout.strip() != f"xmg-e20/{expected}, {name}, x86_64: installed"):
            return False
    return True


def progress(stage):
    # Only fixed stage names go to the GUI. A closed window must never stop pacman.
    try:
        print("stage:" + stage, flush=True)
    except OSError:
        pass


def transact(files, driver):
    # Only the native package transaction is elevated. Never time out or kill pacman.
    progress("authorize")
    with subprocess.Popen(["/usr/bin/pkexec", "--disable-internal-agent", PACMAN,
                           "-U", "--noconfirm", *files], stdin=subprocess.DEVNULL,
                          stdout=subprocess.PIPE, stderr=subprocess.STDOUT) as proc:
        stage = None
        # Treat hook output as optional hints. Never forward it or use it to decide success.
        while line := proc.stdout.readline(4096):
            line = line.lower()
            if driver and any(token in line for token in (b"initcpio", b"initramfs", b"dracut")):
                new = "boot"
            elif driver and stage != "boot" and b"dkms install" in line:
                new = "driver"
            elif stage is None:
                new = "packages" if driver else "application"
            else:
                continue
            if new != stage:
                progress(new)
                stage = new
    if proc.returncode == 126:
        raise Failure("cancelled")
    if proc.returncode:
        raise Failure("failed")


def install(current, v, expected):
    if version(v) <= version(current):
        raise Failure("invalid")
    packages = installed(current)
    # The digest is supplied only by the native worker from the verified release offer.
    # This private directory is removed on success, failed checks and polkit cancellation.
    with tempfile.TemporaryDirectory(prefix="xmg-update-", dir="/tmp") as work:
        root = Path(work)
        archive = root / "download"
        progress("download")
        verified_archive(current, v, "arch", expected, archive, installing=True)
        paths, targets = unpack_packages(archive, root, v, packages)
        for name, path in paths.items():
            if query("-Qp", str(path)) != f"{name} {targets[name]}":
                raise Failure("invalid")
            if package_release(packages[name]) > package_release(targets[name]):
                raise Failure("manual")
        module = module_version(paths[DRIVER]) if DRIVER in paths else None
        upgrades = [name for name in packages if packages[name] != targets[name]]
        files = [str(paths[name]) for name in upgrades]
        # Never silently install additional dependencies or switch package families.
        plan = sorted(query("-Up", "--print-format", "%n %v", *files).splitlines())
        if plan != sorted(f"{name} {targets[name]}" for name in upgrades) or installed(current) != packages:
            raise Failure("manual")
        transact(files, DRIVER in upgrades)
        progress("validate")
        if installed(v) != targets:
            raise Failure("failed")
        if module and not modules_ready(module):
            return "dkms"
        return "installed" if DRIVER in upgrades else "app_installed"


def main(args):
    current, action, *extra = args
    if action == "check":
        v, hashes = check(current)
        return {"status": "available" if v != current else "current", "version": v,
                "native": bool(hashes) and native(current), **hashes}
    v, expected = extra
    if action == "install":
        return {"status": install(current, v, expected)}
    download(current, v, action, expected, Path.home() / "Downloads")
    return {"status": "saved"}


if __name__ == "__main__":
    try:
        if os.getuid() == 0:
            raise Failure("failed")
        result = main(sys.argv[1:])
    except Failure as err:
        result = {"status": str(err)}
    except (OSError, ValueError, tarfile.TarError, subprocess.SubprocessError):
        result = {"status": "failed"}
    print(json.dumps(result))
