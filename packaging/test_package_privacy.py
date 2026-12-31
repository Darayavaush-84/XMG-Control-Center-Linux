"""Regression checks for the Arch packages embedded in release downloads."""

import gzip
import hashlib
import io
import subprocess
import tarfile
import unittest

import package_privacy as privacy


HEADER = b"format = 2\npkgname = example\n"
INFO = HEADER + b"installed = example-build-1-1-any\noptions = strip\ninstalled = example-tool-2-1-any\n"


def mtree(info):
    digest = hashlib.sha256(info).hexdigest()
    return f"./.BUILDINFO time=100.0 size={len(info)} sha256digest={digest}\n".encode()


def package(info=INFO, extra=()):
    entries = [
        (".BUILDINFO", info),
        (".MTREE", gzip.compress(b"#mtree\n" + mtree(info))),
        (".PKGINFO", b"pkgname = example\n"),
        ("usr/bin/example", b"unchanged payload\n"),
        *extra,
    ]
    buffer = io.BytesIO()
    with tarfile.open(fileobj=buffer, mode="w") as archive:
        for name, data in entries:
            entry = tarfile.TarInfo(name)
            entry.size = len(data)
            entry.mode = 0o755 if name.startswith("usr/") else 0o644
            entry.mtime = 100
            archive.addfile(entry, io.BytesIO(data))
    return subprocess.check_output(["zstd", "-qc"], input=buffer.getvalue())


class PackagePrivacy(unittest.TestCase):
    def test_inventory_removed_and_integrity_preserved(self):
        blob = package()
        public = privacy.distribution_package(blob)
        files = privacy.package_files(public)
        expected = HEADER + b"options = strip\n"
        self.assertEqual(files[".BUILDINFO"][1], expected)
        self.assertEqual(gzip.decompress(files[".MTREE"][1]), b"#mtree\n" + mtree(expected))
        self.assertEqual(files[".PKGINFO"][1], b"pkgname = example\n")
        entry, payload = files["usr/bin/example"]
        self.assertEqual(payload, b"unchanged payload\n")
        self.assertEqual((entry.uid, entry.gid, entry.mode, entry.mtime), (0, 0, 0o755, 100))
        self.assertEqual(privacy.distribution_package(public), public)

    def test_optional_inventory_and_spacing(self):
        clean = package(HEADER)
        self.assertEqual(privacy.distribution_package(clean), clean)
        self.assertEqual(privacy.public_buildinfo(HEADER + b"  installed\t= hidden\n"), HEADER)

    def test_fail_closed_on_unexpected_format(self):
        for info in (b"format = 3\n", HEADER + b"unexpected row\n", b""):
            with self.subTest(info=info), self.assertRaises(ValueError):
                privacy.distribution_package(package(info))

    def test_refuse_duplicate_metadata(self):
        for name in (".BUILDINFO", "./.BUILDINFO", ".MTREE"):
            with self.subTest(name=name), self.assertRaises(ValueError):
                privacy.distribution_package(package(extra=[(name, INFO)]))

    def test_invalid_integrity_data_is_not_repaired_silently(self):
        line = mtree(INFO)
        for invalid in (b"", line * 2, mtree(b"X" * len(INFO)), mtree(HEADER),
                        line.replace(b"sha256digest", b"otherdigest")):
            with self.subTest(invalid=invalid), self.assertRaises(ValueError):
                privacy.update_mtree(gzip.compress(invalid), INFO, HEADER)
