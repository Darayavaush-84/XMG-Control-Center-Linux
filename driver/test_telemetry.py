"""Build and run the actual collector against a simulated WMI read callback."""
from pathlib import Path
import subprocess
import tempfile
import unittest


class Telemetry(unittest.TestCase):
    def test_collector(self):
        with tempfile.TemporaryDirectory() as work:
            exe = Path(work) / 'telemetry'
            src = Path(__file__).with_suffix('.c')
            subprocess.run(['cc', '-std=c11', '-O2', '-Wall', '-Wextra', '-Werror',
                            str(src), '-o', str(exe)], check=True)
            subprocess.run([str(exe)], check=True, timeout=10)
