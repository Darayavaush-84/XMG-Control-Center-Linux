"""Release policy tests use a fake transport and no signing credentials."""
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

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
