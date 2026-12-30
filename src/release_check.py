"""Read-only GitHub checks and explicit, unprivileged downloads. No installer."""
import hashlib
import hmac
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

REPO = "Darayavaush-84/XMG-Control-Center-Linux"
LATEST = f"https://api.github.com/repos/{REPO}/releases/latest"
BASE = "xmg-neo-e20-control-center"
LIMIT = 128 * 1024 * 1024


class Failure(Exception):
    pass


def version(text):
    if not isinstance(text, str) or not re.fullmatch(r"(?:0|[1-9][0-9]{0,8})(?:\.(?:0|[1-9][0-9]{0,8})){2}", text):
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
        fetch(f"https://github.com/{REPO}/releases/download/v{v}/{filename}", part, LIMIT)
        with part.open("rb") as stream:
            actual = hashlib.file_digest(stream, "sha256").hexdigest()
        if not hmac.compare_digest(actual, expected):
            raise Failure("invalid")
        try:
            os.link(part, dest)
        except FileExistsError:
            raise Failure("exists") from None


def main(args):
    current, action, *extra = args
    if action == "check":
        v, hashes = check(current)
        return {"status": "available" if v != current else "current", "version": v, **hashes}
    v, expected = extra
    download(current, v, action, expected, Path.home() / "Downloads")
    return {"status": "saved"}


if __name__ == "__main__":
    try:
        if os.getuid() == 0:
            raise Failure("failed")
        result = main(sys.argv[1:])
    except Failure as err:
        result = {"status": str(err)}
    except (OSError, ValueError, subprocess.SubprocessError):
        result = {"status": "failed"}
    print(json.dumps(result))
