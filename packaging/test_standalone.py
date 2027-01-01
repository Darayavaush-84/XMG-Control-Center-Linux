"""Exercise the real self-extractor with a harmless fake setup program."""
import hashlib
from pathlib import Path
import subprocess
import tempfile
import unittest

PACKAGING = Path(__file__).resolve().parent


class StandaloneTests(unittest.TestCase):
    def setUp(self):
        self.base = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.work = self.base / "local folder"
        self.work.mkdir()
        self.bundle = self.base / "xmg-neo-e20-control-center-0.7.5-arch-x86_64"
        self.bundle.mkdir()
        entry = self.bundle / "setup.sh"
        entry.write_text('printf "%s\\n" "$1" > started\ndirname "$0" > directory\nexit 0\n')
        (self.bundle / "packages.sha256").write_text(hashlib.sha256(entry.read_bytes()).hexdigest() + "  setup.sh\n")
        archive = self.base / (self.bundle.name + ".tar.gz")
        subprocess.run(["tar", "-czf", archive.name, self.bundle.name], check=True, cwd=self.base)
        (self.base / "SHA256SUMS").write_text(hashlib.sha256(archive.read_bytes()).hexdigest() + "  " + archive.name + "\n")
        subprocess.run(["bash", PACKAGING / "standalone.sh", "0.7.5"], check=True, cwd=self.base)
        self.file = self.base / "xmg-0.7.5.run"

    def run_file(self, *args):
        return subprocess.run(["bash", self.file, *args], cwd=self.work, stdin=subprocess.DEVNULL,
                              capture_output=True, text=True, timeout=10)

    def test_installer_and_diagnostics(self):
        subprocess.run(["sha256sum", "--status", "-c", self.file.name + ".sha256"], cwd=self.base, check=True)
        for args, expected in (([], "--local"), (["--check"], "--check"), (["--diagnose"], "--diagnose")):
            result = self.run_file(*args)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual((self.work / "started").read_text().strip(), expected)
            self.assertFalse(Path((self.work / "directory").read_text().strip()).exists())

    def test_reject_damaged_archive(self):
        self.file.write_bytes(self.file.read_bytes()[:-2])
        result = self.run_file()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("damaged", result.stderr)
        self.assertFalse((self.work / "started").exists())

    def test_reject_unknown_options(self):
        self.assertNotEqual(self.run_file("--force").returncode, 0)
        self.assertNotEqual(self.run_file("--check", "--local").returncode, 0)
        self.assertFalse((self.work / "started").exists())
