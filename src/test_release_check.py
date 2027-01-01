"""Release policy tests use a fake transport and no signing credentials."""
import hashlib
import io
import tarfile
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import MagicMock, patch

import release_check as r

TAG = "0.10.0"
PAYLOAD = b"sample archive"
DIGEST = hashlib.sha256(PAYLOAD).hexdigest()
META = {"draft": False, "prerelease": False, "tag_name": "v" + TAG}
SUMS = "".join(f"{DIGEST}  {n}\n" for n in [*r.names(TAG).values(), "PKGBUILD"]).encode()


def fake(url, path, limit):
    body = {"latest.json": json.dumps(META).encode(), "SHA256SUMS": SUMS,
            "SHA256SUMS.sigstore.json": b"test bundle", "download": PAYLOAD}
    path.write_bytes(body[path.name])


class Releases(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))

    def test_numeric_versions_and_exact_syntax(self):
        self.assertGreater(r.version(TAG), r.version("0.9.9"))
        for raw in ("v1.2.3", "1.0", "1.02.3", "0.3.2-beta", "0.3.2+1", "1.2.3/../", "", None):
            with self.subTest(raw=raw), self.assertRaises(r.Failure):
                r.version(raw)

    def test_published_stable_only(self):
        for changes in ({"draft": True}, {"prerelease": True}, {"tag_name": "v2.0.0-rc"},
                        {"tag_name": "latest"}, {"draft": None}, {"tag_name": "v0.1.0"}):
            with patch.object(r, "fetch", side_effect=lambda u,p,l: p.write_text(json.dumps(META | changes))) as get:
                with self.assertRaises(r.Failure):
                    r.check("0.6.3")
                self.assertEqual(get.call_count, 1)

    def test_no_download_for_current_build(self):
        with patch.object(r, "fetch", side_effect=fake) as get:
            self.assertEqual(r.check(TAG), (TAG, {}))
            get.assert_called_once()
            self.assertEqual(get.call_args.args[0], r.LATEST)

    def test_new_release_pins_identity_and_issuer(self):
        with patch.object(r, "fetch", side_effect=fake) as get, patch.object(r.subprocess, "run") as verify:
            verify.return_value.returncode = 0
            self.assertEqual(r.check("0.6.3"), (TAG, {"arch": DIGEST, "source": DIGEST}))
            self.assertEqual(get.call_count, 3)
            args = verify.call_args.args[0]
            self.assertIn("https://github.com/" + r.REPO + "/.github/workflows/release.yml@refs/tags/v" + TAG, args)
            self.assertIn("https://token.actions.githubusercontent.com", args)
            self.assertFalse(any("--insecure" in a or "--ignore" in a for a in args))

    def test_verifier_error_or_missing_executable_blocks_offer(self):
        with patch.object(r, "fetch", side_effect=fake), patch.object(r.subprocess, "run") as verify:
            verify.return_value.returncode = 1
            with self.assertRaisesRegex(r.Failure, "invalid"):
                r.check("0.6.3")
            verify.side_effect = FileNotFoundError()
            with self.assertRaisesRegex(r.Failure, "tools"):
                r.check("0.6.3")

    def test_manifest_binds_tag_and_files(self):
        with patch.object(r.subprocess, "run") as verify:
            verify.return_value.returncode = 0
            for data in (b"", SUMS + SUMS, SUMS.replace(b"PKGBUILD", b"../PKGBUILD"),
                         SUMS.replace(b"0.10.0", b"0.9.0"), SUMS.splitlines()[0], SUMS[1:]):
                (self.root / "SHA256SUMS").write_bytes(data)
                with self.assertRaisesRegex(r.Failure, "invalid"):
                    r.verify(self.root, TAG)

    def test_sha_mismatch_never_publishes_any_file(self):
        with patch.object(r, "fetch", side_effect=fake):
            with self.assertRaisesRegex(r.Failure, "invalid"):
                r.download("0.6.3", TAG, "arch", "0"*64, self.root)
            self.assertFalse(list(self.root.iterdir()))

    def test_download_cannot_overwrite_user_files(self):
        with patch.object(r, "fetch", side_effect=fake):
            for kind, filename in r.names(TAG).items():
                r.download("0.6.3", TAG, kind, DIGEST, self.root)
                file = self.root / filename
                self.assertEqual(file.read_bytes(), PAYLOAD)
                file.write_bytes(b"keep")
                with self.assertRaisesRegex(r.Failure, "exists"):
                    r.download("0.6.3", TAG, kind, DIGEST, self.root)
                self.assertEqual(file.read_bytes(), b"keep")

    def test_transport_handles_github_errors(self):
        for code, message in [(404, "missing"), (403, "limited"), (429, "limited"), (503, "offline")]:
            with patch.object(r.subprocess, "run", return_value=subprocess.CompletedProcess([],0,str(code).encode())) as proc:
                with self.assertRaisesRegex(r.Failure, message):
                    r.check("0.6.3")
                args = proc.call_args.args[0]
                self.assertEqual(args[:2], ["/usr/bin/curl", "-q"])
                self.assertIn("=https", args)
                self.assertNotIn("--location", args)
                self.assertIn("--max-filesize", args)
                self.assertIn("--max-time", args)
                self.assertEqual(args[-1], r.LATEST)


class NativeUpgrade(unittest.TestCase):
    def setUp(self):
        self.temp = None
        self.start = {r.BASE: "0.6.4-1", r.DRIVER: "0.6.1-1"}
        self.packages = self.start.copy()
        self.plan_extra = False
        self.result = 0
        self.files = []
        self.end = f"{TAG}-2"
        self.targets = {r.BASE: self.end, r.DRIVER: "0.7.5-1"}
        self.pack(self.targets.items())
        self.stages = []
        self.output = b"loading packages...\n==> dkms install xmg-e20/0.4.0\n==> Creating initcpio image\n"
        self.enterContext(patch.object(r, "progress", side_effect=self.stages.append))
        self.enterContext(patch.object(r.subprocess, "Popen", side_effect=self.popen))
        self.enterContext(patch.object(r, "fetch", side_effect=self.fetch))
        self.enterContext(patch.object(r, "query", side_effect=self.query))
        self.enterContext(patch.object(r.subprocess, "run", side_effect=self.transaction))
        self.enterContext(patch.object(Path, "glob", return_value=[Path("/usr/lib/modules/test/pkgbase")]))
        self.dkms_ok = True
        self.disk_version = "0.4.0"

    def pack(self, packages):
        self.buffer = io.BytesIO()
        with tarfile.open(fileobj=self.buffer, mode="w:gz") as archive:
            for name, release in [*packages, ("other", self.end)]:
                member = tarfile.TarInfo(f"{r.names(TAG)['arch'][:-7]}/{name}-{release}-x86_64.pkg.tar.zst")
                body = name.encode()
                member.size = len(body)
                archive.addfile(member, io.BytesIO(body))
        self.digest = hashlib.sha256(self.buffer.getvalue()).hexdigest()

    def fetch(self, url, dest, limit):
        self.temp = dest.parent
        self.assertEqual(self.temp.stat().st_mode & 0o777, 0o700)
        dest.write_bytes(self.buffer.getvalue())

    def query(self, *args):
        if args == ("-Qoq", "/usr/bin/xmg-control-center"):
            return r.BASE
        if args[0] == "-Q":
            if args[1] not in self.packages:
                raise r.Failure("manual")
            return f"{args[1]} {self.packages[args[1]]}"
        if args[0] == "-Qp":
            name = Path(args[1]).read_text()
            return f"{name} {self.targets[name]}"
        if args[0] == "-Qqlp":
            return "/usr/src/xmg-e20-0.4.0/dkms.conf"
        if args[0] == "-Up":
            return "\n".join(f"{n} {self.targets[n]}" for n in self.start
                             if self.packages[n] != self.targets[n]) + ("\nother 1.0" if self.plan_extra else "")
        self.fail(args)

    def transaction(self, args, **kwargs):
        if args[0] == "/usr/bin/modinfo":
            return subprocess.CompletedProcess(args, 0, self.disk_version)
        if args[0] == "/usr/bin/dkms":
            self.assertEqual(args[-2:], ["-v", "0.4.0"])
            return subprocess.CompletedProcess(args, 0, "xmg-e20/0.4.0, test, x86_64: " +
                                               ("installed" if self.dkms_ok else "built"))
        self.fail(args)

    def popen(self, args, **kwargs):
        self.assertIs(kwargs["stdout"], subprocess.PIPE)
        self.assertIs(kwargs["stderr"], subprocess.STDOUT)
        self.assertNotIn("timeout", kwargs)
        self.assertEqual(args[:5], ["/usr/bin/pkexec", "--disable-internal-agent", r.PACMAN, "-U", "--noconfirm"])
        self.files = [Path(p) for p in args[5:]]
        self.assertTrue(all(f.parent == self.temp and f.is_file() for f in self.files))
        self.assertEqual([f.read_text() for f in self.files],
                         [n for n in self.start if self.packages[n] != self.targets[n]])
        if self.result == 0:
            for f in self.files:
                name = f.read_text()
                self.packages[name] = self.targets[name]
        proc = MagicMock()
        proc.__enter__.return_value = proc
        proc.stdout = io.BytesIO(self.output)
        proc.returncode = self.result
        return proc

    def test_current_driver_is_verified_but_not_reinstalled(self):
        self.packages[r.DRIVER] = self.targets[r.DRIVER]
        self.assertEqual(r.install("0.6.4", TAG, self.digest), "app_installed")
        self.assertEqual(self.stages, ["download", "verify", "authorize", "application", "validate"])
        self.assertEqual(self.packages[r.DRIVER], "0.7.5-1")
        self.assertEqual(len(self.files), 1)

    def test_stale_module_on_disk_after_successful_dkms(self):
        self.disk_version = "0.3.1"
        self.assertEqual(r.install("0.6.4", TAG, self.digest), "dkms")

    def test_native_transaction_and_cleanup(self):
        self.assertEqual(r.install("0.6.4", TAG, self.digest), "installed")
        self.assertEqual(len(self.files), 2)
        self.assertEqual(self.stages, ["download", "verify", "authorize", "packages", "driver", "boot", "validate"])
        self.assertEqual(self.packages, self.targets)
        self.assertFalse(self.temp.exists())

    def test_app_only_does_not_add_driver(self):
        self.start.pop(r.DRIVER)
        self.packages = self.start.copy()
        self.assertEqual(r.install("0.6.4", TAG, self.digest), "app_installed")
        self.assertNotIn(r.DRIVER, self.packages)
        self.assertEqual(len(self.files), 1)
        self.assertFalse(self.temp.exists())

    def test_duplicate_wrong_tag_or_malformed_package_never_prompts(self):
        for entries in ([(r.BASE, "0.9.9-2"), (r.DRIVER, "0.7.5-1")],
                        [*self.targets.items(), (r.DRIVER, "0.7.0-1")],
                        [(r.BASE, self.end), (r.DRIVER, "0.7.5-01")],
                        [(r.BASE, self.end), (r.DRIVER, "0.7.5-2")],
                        [(r.BASE, self.end)]):
            with self.subTest(entries=entries), self.assertRaisesRegex(r.Failure, "invalid"):
                self.pack(entries)
                r.install("0.6.4", TAG, self.digest)
            self.assertFalse(self.files)
            self.assertFalse(self.temp.exists())

    def test_driver_is_checked_even_if_skipped(self):
        self.packages[r.DRIVER] = self.targets[r.DRIVER]
        self.dkms_ok = False
        self.assertEqual(r.install("0.6.4", TAG, self.digest), "dkms")
        self.assertEqual(len(self.files), 1)
        self.assertEqual(self.stages[-1], "validate")

    def test_no_hook_output_is_required_for_success(self):
        self.output = b""
        self.assertEqual(r.install("0.6.4", TAG, self.digest), "installed")
        self.assertEqual(self.stages, ["download", "verify", "authorize", "validate"])

    def test_repeated_hook_output_is_filtered_and_never_passed_through(self):
        self.output = (b"pacman: \xff private text\n" + b"x" * 8000 + b"\n" +
                       b"==> dkms install --no-depmod xmg-e20/0.4.0 -k test\n" * 2 +
                       b"==> Creating initramfs image\n" * 2 + b"==> dkms install\n")
        self.assertEqual(r.install("0.6.4", TAG, self.digest), "installed")
        self.assertEqual(self.stages, ["download", "verify", "authorize", "packages", "driver", "boot", "validate"])

    def test_cleanup_on_auth_cancel_and_pacman_failure(self):
        self.output = b""
        for self.result, expected in ((126, "cancelled"), (127, "failed"), (1, "failed")):
            with self.assertRaisesRegex(r.Failure, expected):
                r.install("0.6.4", TAG, self.digest)
            self.assertFalse(self.temp.exists())
            self.assertNotIn("validate", self.stages)

    def test_bad_digest_never_prompts(self):
        with self.assertRaisesRegex(r.Failure, "invalid"):
            r.install("0.6.4", TAG, "0"*64)
        self.assertFalse(self.temp.exists())
        self.assertFalse(self.files)
        self.assertEqual(self.stages, ["download", "verify"])

    def test_non_native_or_stale_session_is_rejected(self):
        self.assertFalse(r.native("0.6.3"))
        with self.assertRaisesRegex(r.Failure, "manual"):
            r.install("0.6.3", TAG, self.digest)
        self.assertIsNone(self.temp)

    def test_dkms_failure_warns_after_package_install(self):
        self.dkms_ok = False
        self.assertEqual(r.install("0.6.4", TAG, self.digest), "dkms")
        self.assertFalse(self.temp.exists())

    def test_unexpected_packages_block_install(self):
        self.plan_extra = True
        with self.assertRaisesRegex(r.Failure, "manual"):
            r.install("0.6.4", TAG, self.digest)
        self.assertFalse(self.files)
        self.assertFalse(self.temp.exists())

    def test_no_downgrade(self):
        self.packages[r.DRIVER] = "1.0.0-1"
        with self.assertRaisesRegex(r.Failure, "manual"):
            r.install("0.6.4", TAG, self.digest)
        self.assertFalse(self.files)
        self.assertFalse(self.temp.exists())

    def test_archive_members_cannot_redirect_extraction(self):
        for typ in (tarfile.SYMTYPE, tarfile.LNKTYPE, tarfile.DIRTYPE):
            with tempfile.TemporaryDirectory() as work:
                arc = Path(work) / "download"
                with tarfile.open(arc, "w:gz") as f:
                    member = tarfile.TarInfo(f"{r.names(TAG)['arch'][:-7]}/{r.BASE}-{self.end}-x86_64.pkg.tar.zst")
                    member.type = typ
                    member.linkname = "../outside"
                    f.addfile(member)
                with self.assertRaisesRegex(r.Failure, "invalid"):
                    r.unpack_packages(arc, Path(work), TAG, {r.BASE: "0.6.4-1"})
                self.assertEqual(list(Path(work).iterdir()), [arc])
