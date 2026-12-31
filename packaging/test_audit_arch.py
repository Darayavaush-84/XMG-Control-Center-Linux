"""Offline cases for Arch Security Tracker data and build decisions."""

import importlib.util
import io
import json
from pathlib import Path
import subprocess
from types import SimpleNamespace
import unittest
from unittest import mock


spec = importlib.util.spec_from_file_location("audit_arch", Path(__file__).with_name("audit_arch.py"))
audit = importlib.util.module_from_spec(spec)
spec.loader.exec_module(audit)


def compare(a, b):
    return int(a) - int(b)


class ArchAdvisories(unittest.TestCase):
    group = dict(name="AVG-42", status="Fixed", packages=["tool"], affected="9", fixed="10")

    def test_only_installed_older_versions_block(self):
        group = dict(self.group, packages=["tool", "other", "absent", "new"])
        installed = {"tool": "9", "other": "10", "new": "11", "unrelated": "1"}
        failures, warnings = audit.check([group], installed, compare)
        self.assertEqual(warnings, [])
        self.assertEqual(failures, ["tool 9 https://security.archlinux.org/AVG-42 (fixed in 10)"])

    def test_not_affected_is_skipped(self):
        safe = dict(self.group, status="Not affected")
        self.assertEqual(audit.check([safe], {"tool": "9"}, compare), ([], []))

    def test_exact_vulnerable_version_without_fix_blocks(self):
        group = dict(self.group, status="Vulnerable", fixed=None)
        failures, warnings = audit.check([group], {"tool": "9"}, compare)
        self.assertEqual(len(failures), 1)
        self.assertFalse(warnings)

    def test_missing_fixed_version_is_visible_for_review(self):
        for status, installed in (("Unknown", "9"), ("Vulnerable", "11")):
            with self.subTest(status=status):
                group = dict(self.group, status=status, fixed=None)
                failures, warnings = audit.check([group], {"tool": installed}, compare)
                self.assertFalse(failures)
                self.assertEqual(len(warnings), 1)
                self.assertIn("AVG-42", warnings[0])

    def test_missing_or_unexpected_input_cannot_pass(self):
        for data in (None, [], {}, [dict(self.group, packages=[])],
                     [dict(self.group, name="AVG-1\ninvalid")],
                     [dict(self.group, status="Unexpected")], [dict(self.group, fixed=None)]):
            with self.subTest(data=data), self.assertRaises(ValueError):
                audit.check(data, {"tool": "9"}, compare)
        with self.assertRaises(ValueError):
            audit.check([self.group], {}, compare)

    def test_tracker_failure_or_html_stops_the_check(self):
        with mock.patch.dict("sys.modules", pyalpm=mock.Mock()):
            with mock.patch.object(subprocess, "check_output", return_value=b"<html>redirect</html>"):
                with self.assertRaisesRegex(SystemExit, "Invalid response"):
                    audit.main()
            with mock.patch.object(subprocess, "check_output", side_effect=subprocess.TimeoutExpired("curl", 60)):
                with self.assertRaises(subprocess.TimeoutExpired):
                    audit.main()

    def test_blocking_check_does_not_log_unrelated_packages(self):
        alpm = mock.Mock(vercmp=compare)
        alpm.Handle.return_value.get_localdb.return_value.pkgcache = [
            SimpleNamespace(name="tool", version="9"),
            SimpleNamespace(name="unrelated", version="9"),
        ]
        with (mock.patch.dict("sys.modules", pyalpm=alpm),
              mock.patch.object(subprocess, "check_output", return_value=json.dumps([self.group])) as fetch,
              mock.patch("sys.stdout", new_callable=io.StringIO) as out):
            with self.assertRaisesRegex(SystemExit, "Resolve"):
                audit.main()
        self.assertIn("AVG-42", out.getvalue())
        self.assertNotIn("unrelated", out.getvalue())
        self.assertNotIn("unrelated", str(fetch.call_args))
