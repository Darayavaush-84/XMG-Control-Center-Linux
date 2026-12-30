"""Build and run the actual controls against a simulated WMI read callback."""
from pathlib import Path
import re
import subprocess
import tempfile
import unittest


class Controls(unittest.TestCase):
    def test_state_machine(self):
        self.compile_and_check("test_controls.c")

    def test_curve_transitions_and_recovery(self):
        self.compile_and_check("test_curves.c")

    def test_profile_protocol_and_physical_priority(self):
        self.compile_and_check("test_profiles.c")

    def test_coherent_samples_and_invalid_readings(self):
        self.compile_and_check("test_samples.c")

    def test_device_callbacks_and_pm_lifecycle(self):
        # Only the userspace harness supplies fake kernel services. Build
        # the very same C callbacks that are linked by the DKMS module.
        with tempfile.TemporaryDirectory() as work:
            exe = Path(work) / 'device'
            source = Path(__file__).with_name('test_device.c')
            header = (source.parent / 'e20/e20.h').read_text()
            (exe.parent / 'linux').mkdir()
            for name in re.findall(r'^#include <(linux/[a-z_]+\.h)>', header, re.M):
                (exe.parent / name).touch()
            subprocess.run(['cc', '-std=c11', '-O2', '-Wall', '-Wextra', '-Werror',
                            '-Wno-unused-parameter', '-I', work, str(source), '-o', str(exe)], check=True)
            subprocess.run([str(exe)], check=True, timeout=10)

    def compile_and_check(self, file):
        with tempfile.TemporaryDirectory() as work:
            exe = Path(work) / 'controls'
            src = Path(__file__).with_name(file)
            subprocess.run(['cc', '-std=c11', '-O2', '-Wall', '-Wextra', '-Werror',
                            str(src), '-o', str(exe)], check=True)
            subprocess.run([str(exe)], check=True, timeout=10)
