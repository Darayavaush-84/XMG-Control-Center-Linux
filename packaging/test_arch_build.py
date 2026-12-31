"""Exercise the release container lifecycle using an offline Docker stand-in."""
import os
from pathlib import Path
import subprocess
import tempfile
import unittest


SCRIPT = Path(__file__).with_name("arch-build.sh")
FAKE = """#!/usr/bin/bash
set -eu
echo "$*" >> "$TEST_LOG"
case "$1" in
    run) echo test-container ;;
    inspect)
        case "$*" in
            *Mounts*) echo "$MOUNTS" ;;
            *Networks*) echo "$NETWORKS" ;;
            *) exit 8 ;;
        esac ;;
    exec)
        case "$*" in
            *--strip-components*) cat >/dev/null ;;
            *audit_arch.py*) exit "$ARCH_RC" ;;
            *"cargo audit"*) exit "$RUST_RC" ;;
            *"cargo fetch"*) exit "$FETCH_RC" ;;
            *package.sh*) exit "$BUILD_RC" ;;
        esac ;;
    network) exit "$DISCONNECT_RC" ;;
    cp)
        case "$3" in
            */SHA256SUMS)
                (cd "$(dirname "$3")"; sha256sum ./*.tar.gz PKGBUILD) > "$3" ;;
            *.sha256)
                (cd "$(dirname "$3")"; sha256sum ./*.run) > "$3" ;;
            *) echo fixture > "$3" ;;
        esac ;;
    rm) [[ $3 == test-container ]] ;;
    *) exit 9 ;;
esac
"""


class BuildIsolation(unittest.TestCase):
    def setUp(self):
        self.base = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.source = self.base / "source.tar.gz"
        self.source.write_bytes(b"fixture")
        self.output = self.base / "out"
        docker = self.base / "docker"
        docker.write_text(FAKE)
        docker.chmod(0o700)
        self.log = self.base / "calls"

    def invoke(self, *args, ok=False, **settings):
        self.log.write_text("")
        env = dict(PATH=f"{self.base}:/usr/bin:/bin", TEST_LOG=str(self.log),
                   MOUNTS="0", NETWORKS="0", DISCONNECT_RC="0", BUILD_RC="0",
                   ARCH_RC="0", RUST_RC="0", FETCH_RC="0")
        env.update(settings)
        p = subprocess.run(["bash", SCRIPT, self.source, "0.7.0-1", self.output, *args],
                           env=env, capture_output=True, text=True, timeout=10)
        self.assertEqual(p.returncode == 0, ok, p.stderr)
        calls = self.log.read_text()
        if calls:
            self.assertTrue(calls.endswith("rm -f test-container\n"))
        return calls

    def test_isolated_build_order(self):
        log = self.invoke(ok=True)
        self.assertRegex(log, r"archlinux:base-devel@sha256:[0-9a-f]{64}")
        self.assertNotIn("--mount", log)
        self.assertNotIn("--privileged", log)
        self.assertIn("--user builder", log)
        self.assertIn("cargo-audit pyalpm", log)
        self.assertLess(log.index("--strip-components"), log.index("audit_arch.py"))
        self.assertLess(log.index("audit_arch.py"), log.index("cargo audit --deny warnings"))
        self.assertLess(log.index("cargo audit --deny warnings"), log.index("cargo fetch --locked"))
        self.assertLess(log.index("cargo fetch --locked"), log.index("network disconnect"))
        self.assertLess(log.index("network disconnect"), log.index("CARGO_NET_OFFLINE=true"))
        self.assertLess(log.index("CARGO_NET_OFFLINE=true"), log.index("package.sh --container"))
        self.assertEqual(len(list(self.output.iterdir())), 6)

    def test_failed_checks_stop_both_paths_before_build_or_export(self):
        for fault in ("ARCH_RC", "RUST_RC", "FETCH_RC"):
            for args in ((), ("--audit-only",)):
                with self.subTest(fault=fault, args=args):
                    log = self.invoke(*args, **{fault: "1"})
                    self.assertNotIn("package.sh --container", log)
                    self.assertNotIn("cp test-container", log)
                    self.assertFalse(self.output.exists())

    def test_audit_only_never_touches_signed_output(self):
        self.output.mkdir()
        signed = self.output / "SHA256SUMS.sigstore.json"
        signed.write_text("existing")
        log = self.invoke("--audit-only", ok=True)
        self.assertIn("audit_arch.py", log)
        self.assertIn("cargo audit --deny warnings", log)
        self.assertIn("cargo fetch --locked", log)
        self.assertNotIn("package.sh --container", log)
        self.assertNotIn("cp test-container", log)
        self.assertEqual(list(self.output.iterdir()), [signed])
        self.assertEqual(signed.read_text(), "existing")

    def test_unknown_option_cannot_skip_checks(self):
        self.assertEqual(self.invoke("--skip-audit"), "")

    def test_refuse_mounts_or_remaining_network(self):
        for fault in ("MOUNTS", "DISCONNECT_RC", "NETWORKS"):
            with self.subTest(fault=fault):
                log = self.invoke(**{fault: "1"})
                self.assertNotIn("package.sh --container", log)
                self.assertFalse(self.output.exists())

    def test_remove_failed_builder_without_exporting(self):
        self.assertNotIn("cp test-container", self.invoke(BUILD_RC="1"))
        self.assertFalse(self.output.exists())

    def test_keep_existing_signed_release(self):
        self.output.mkdir()
        signed = self.output / "SHA256SUMS.sigstore.json"
        signed.write_text("existing")
        self.assertEqual(self.invoke(), "")
        self.assertEqual(signed.read_text(), "existing")
