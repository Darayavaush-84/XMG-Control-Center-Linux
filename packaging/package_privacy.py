"""Remove makepkg's host package inventory from XMG distribution packages."""

import copy
import gzip
import hashlib
import io
import posixpath
from pathlib import Path
import re
import subprocess
import sys
import tarfile


def public_buildinfo(data):
    # BUILDINFO v2 permits zero "installed" entries. Preserve all other fields.
    lines = data.splitlines(keepends=True)
    if not lines or lines[0].strip() != b"format = 2":
        raise ValueError("Unsupported BUILDINFO format")
    kept = []
    for line in lines:
        key, sep, _ = line.partition(b"=")
        if not sep or not re.fullmatch(rb"[a-z0-9_]+", key.strip()):
            raise ValueError("Unexpected BUILDINFO entry")
        if key.strip() != b"installed":
            kept.append(line)
    return b"".join(kept)


def update_mtree(data, before, after):
    # makepkg records the file length and SHA-256 in the compressed mtree.
    lines = gzip.decompress(data).splitlines(keepends=True)
    matches = [i for i, line in enumerate(lines) if line.startswith(b"./.BUILDINFO ")]
    if len(matches) != 1:
        raise ValueError("Expected one BUILDINFO entry in MTREE")
    index = matches[0]
    fields = lines[index].split()
    if [x.partition(b"=")[0] for x in fields if b"digest=" in x] != [b"sha256digest"]:
        raise ValueError("Unexpected BUILDINFO digest format")
    for key, encode in ((b"size=", lambda b: str(len(b)).encode()),
                        (b"sha256digest=", lambda b: hashlib.sha256(b).hexdigest().encode())):
        previous = key + encode(before)
        if [x for x in fields if x.startswith(key)] != [previous]:
            raise ValueError("BUILDINFO does not match MTREE")
        fields[fields.index(previous)] = key + encode(after)
    lines[index] = b" ".join(fields) + b"\n"
    return gzip.compress(b"".join(lines), mtime=0)


def package_files(blob):
    # Work in memory. Never unpack the source package onto the host filesystem.
    raw = subprocess.check_output(["zstd", "-qd", "-c"], input=blob)
    with tarfile.open(fileobj=io.BytesIO(raw), mode="r:") as archive:
        files = {}
        for member in archive:
            if (member.name in files or member.name != posixpath.normpath(member.name)
                    or not (member.isfile() or member.isdir())):
                raise ValueError("Unexpected package member")
            files[member.name] = (member, archive.extractfile(member).read() if member.isfile() else None)
    if any(name not in files or not files[name][0].isfile()
           for name in (".BUILDINFO", ".MTREE", ".PKGINFO")):
        raise ValueError("Missing package metadata")
    return files


def distribution_package(blob):
    files = package_files(blob)
    original = files[".BUILDINFO"][1]
    clean = public_buildinfo(original)
    tree = update_mtree(files[".MTREE"][1], original, clean)
    if original == clean:
        return blob
    replacements = {".BUILDINFO": clean, ".MTREE": tree}
    buffer = io.BytesIO()
    with tarfile.open(fileobj=buffer, mode="w") as archive:
        for name, (entry, content) in files.items():
            entry = copy.copy(entry)
            if name in replacements:
                content = replacements[name]
                entry.size = len(content)
            archive.addfile(entry, io.BytesIO(content) if content is not None else None)
    result = subprocess.check_output(["zstd", "-q", "-9", "-c"], input=buffer.getvalue())
    check = package_files(result)
    if check.keys() != files.keys():
        raise ValueError("Unexpected package contents")
    info = check[".BUILDINFO"][1]
    if public_buildinfo(info) != info:
        raise ValueError("Package still includes the build host inventory")
    for name, (entry, content) in files.items():
        new_entry, new_content = check[name]
        if new_content != replacements.get(name, content) or any(
                getattr(new_entry, field) != getattr(entry, field)
                for field in ("mode", "uid", "gid", "type", "mtime")):
            raise ValueError("Package verification failed")
    return result


if __name__ == "__main__":
    source, destination = map(Path, sys.argv[1:])
    result = distribution_package(source.read_bytes())
    with destination.open("xb") as output:
        output.write(result)
