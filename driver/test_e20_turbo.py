"""Use ordinary files for policy readback and simulate a delayed controller."""
import errno
from pathlib import Path
import tempfile
import unittest
from unittest.mock import Mock, patch
from xml.etree import ElementTree

import e20_boot as boot
import e20_turbo as turbo


class Limits(unittest.TestCase):
    def setUp(self):
        root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.enterContext(patch.object(turbo, "CPU", root))
        self.enterContext(patch.object(turbo, "ROOT", root))
        (root / "e20-turbo").touch()
        (root / "online").write_text("0-15")
        (root / "intel_pstate").mkdir()
        (root / "intel_pstate/status").write_text("active")
        (root / "intel_pstate/no_turbo").write_text("0")
        for i in range(16):
            p = root / "cpufreq" / f"policy{i}"
            p.mkdir(parents=True)
            for key, value in (("scaling_driver", "intel_pstate"), ("scaling_min_freq", "800000"),
                               ("cpuinfo_max_freq", "5100000"), ("scaling_max_freq", "5100000")):
                (p / key).write_text(value + "\n")
        self.paths = turbo.policies()
        self.enterContext(patch.object(turbo, "check_machine"))

    def test_allowed_and_expected(self):
        for target in turbo.LEVELS:
            turbo.apply(target)
            self.assertTrue(all(turbo.read(p) == target + "000" for p in self.paths))
            turbo.apply("5100", target)
        for args in [("4201", "5100"), ("4000", "4900")]:
            with self.assertRaises(ValueError):
                turbo.apply(*args)
        with patch.object(turbo, "write") as write:
            turbo.apply("5100", "5100")
            write.assert_not_called()

    def test_preserve_other_limits(self):
        turbo.apply("4500")
        with self.assertRaises(ValueError):
            turbo.apply("4700")
        self.paths[10].write_text("4200000\n")
        with self.assertRaises(ValueError):
            turbo.apply("4000", "4500")
        self.assertEqual(turbo.read(self.paths[0]), "4500000")

    def test_incomplete_or_disabled(self):
        with self.assertRaises(ValueError):
            turbo.change(self.paths[:-1], "4500", "5100")
        (turbo.CPU / "intel_pstate/no_turbo").write_text("1")
        with self.assertRaises(ValueError):
            turbo.apply("4500")

    def test_rollback(self):
        real = turbo.write
        for concurrent in [False, True]:
            def fail(path, value):
                if path == self.paths[9]:
                    if concurrent:
                        real(self.paths[0], "4200000")
                    raise OSError("write failed")
                real(path, value)
            with patch.object(turbo, "write", fail), self.assertRaises(OSError):
                turbo.apply("4500")
            self.assertTrue(all(turbo.read(p) == "5100000" for p in self.paths[1:]))
            self.assertEqual(turbo.read(self.paths[0]), "4200000" if concurrent else "5100000")

    def test_delayed_policies_both_directions(self):
        real = turbo.write
        pending = {}
        def request(path, value):
            pending[path] = value

        def publish(_):
            # One policy per tick, with the first CPU updated last.
            if pending:
                real(*pending.popitem())

        with patch.object(turbo, "write", request), patch("time.sleep", publish):
            for target, old in [("4500", "5100"), ("5100", "4500")]:
                turbo.apply(target, old)
                self.assertFalse(pending)
                self.assertTrue(all(turbo.read(p) == target + "000" for p in self.paths))

    def test_delayed_rollback_cancels_pending_requests(self):
        real = turbo.write
        pending = {}
        def request(path, value):
            if path == self.paths[4] and value == "4500000":
                raise OSError("write failed")
            pending[path] = value
            if path == self.paths[0] and value == "4500000":
                real(path, pending.pop(path))

        def publish(_):
            for path, value in pending.items():
                real(path, value)
            pending.clear()

        with patch.object(turbo, "write", request), patch("time.sleep", publish):
            with self.assertRaisesRegex(OSError, "write failed"):
                turbo.apply("4500")
            self.assertTrue(all(turbo.read(p) == "5100000" for p in self.paths))
            publish(0)
            self.assertTrue(all(turbo.read(p) == "5100000" for p in self.paths))

    def test_timeout_cancels_even_the_last_pending_request(self):
        real = turbo.write
        delayed = self.paths[-1]
        def request(path, value):
            if path != delayed or value != "4500000":
                real(path, value)

        with patch.object(turbo, "write", side_effect=request) as writes, \
                patch("time.monotonic", return_value=0) as clock, patch("time.sleep") as delay:
            def tick(seconds):
                clock.return_value += seconds
            delay.side_effect = tick
            with self.assertRaisesRegex(OSError, "unconfirmed frequency"):
                turbo.apply("4500")
            writes.assert_any_call(delayed, "5100000")
            self.assertTrue(all(turbo.read(p) == "5100000" for p in self.paths))

    def test_second_read_catches_external_change(self):
        def mutate(_):
            turbo.write(self.paths[2], "4200000")
        with patch("time.sleep", mutate), self.assertRaisesRegex(OSError, "rollback not confirmed"):
            turbo.apply("4500")
        self.assertEqual(turbo.read(self.paths[2]), "4200000")
        self.assertTrue(all(turbo.read(p) == "5100000" for p in self.paths if p != self.paths[2]))

    def test_account_and_policy(self):
        policy = ElementTree.parse(Path(__file__).with_name("local.xmg.e20.turbo.policy"))
        self.assertEqual([x.text for x in policy.findall("action/defaults/*")], ["no", "no", "yes"])
        self.assertEqual(policy.findtext("action/annotate"), "/usr/lib/xmg-control-center/e20-turbo")
        with patch.object(turbo.os, "geteuid", return_value=0), patch.object(
                turbo.runpy, "run_path", return_value={"authorized": lambda: False}):
            self.assertEqual(turbo.main(["4500", "5100"]), 2)
            self.assertEqual(turbo.main(["4500", "5100", "extra"]), 2)
        self.assertEqual(turbo.read(self.paths[0]), "5100000")


class Boot(unittest.TestCase):
    def setUp(self):
        root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        (root / "e20-control").touch()
        self.enterContext(patch.object(boot, "ROOT", root))
        self.enterContext(patch.object(boot, "CONFIG", root / "startup"))
        self.systemctl = self.enterContext(patch.object(boot, "systemctl"))
        self.turbo = dict(LEVELS=turbo.LEVELS, check_machine=Mock(), policies=Mock(), apply=Mock())
        self.control = dict(online=Mock(return_value=True), device=lambda: root,
                            read=Mock(return_value="balanced auto rw"), limits=lambda: (35, 60),
                            PROFILES={"balanced": (35, 60), "overboost": (120, 120)},
                            apply=Mock(return_value=0))
        self.enterContext(patch.object(boot.runpy, "run_path", return_value=self.control))
        self.sleep = self.enterContext(patch.object(boot.time, "sleep"))
        self.enterContext(patch.object(boot.time, "monotonic", side_effect=range(200)))

    def restore(self, mode="overboost", limit="4500"):
        with patch.object(boot, "load", return_value=(mode, limit)):
            boot.restore(self.turbo, mode, limit)

    def test_save_just_enables_and_disable_removes(self):
        boot.save("balanced", "4500", self.turbo)
        self.systemctl.assert_called_once_with("enable")
        self.turbo["apply"].assert_not_called()
        self.assertEqual(boot.CONFIG.stat().st_mode & 0o777, 0o644)
        self.assertEqual(boot.parse(boot.CONFIG.read_text(), turbo.LEVELS), ("balanced", "4500"))
        self.systemctl.side_effect = OSError("failed")
        with self.assertRaises(OSError):
            boot.save("overboost", "keep", self.turbo)
        self.assertEqual(boot.CONFIG.read_text(), "v1 balanced 4500\n")
        self.systemctl.reset_mock(side_effect=True)
        with patch.object(boot.os, "geteuid", return_value=0):
            self.assertEqual(boot.main(["disable"]), 0)
        self.systemctl.assert_called_once_with("disable")
        self.assertFalse(boot.CONFIG.exists())

    def test_invalid(self):
        for mode, value in [("keep","keep"), ("boost","4500"), ("balanced","5000"), ("keep","4500\n")]:
            with self.assertRaises(ValueError):
                boot.save(mode, value, self.turbo)
        self.systemctl.assert_not_called()
        boot.CONFIG.write_text("v1 balanced 4500\n")
        boot.CONFIG.chmod(0o666)
        with self.assertRaises(ValueError):
            boot.load(turbo.LEVELS)

    def test_delay_and_confirm(self):
        self.control["read"].side_effect = [OSError(errno.EPROTO, "initializing"), "balanced auto rw"]
        self.restore()
        self.sleep.assert_called_once_with(1)
        self.turbo["apply"].assert_called_once_with("4500")
        self.control["apply"].assert_called_once_with("overboost", "balanced")

    def test_battery(self):
        self.control["online"].return_value = False
        self.restore()
        self.turbo["apply"].assert_called_once_with("4500")
        self.control["read"].assert_not_called()
        self.control["apply"].assert_not_called()

    def test_preserve_buttons(self):
        self.control["read"].return_value = "overboost auto rw"
        self.control["limits"] = lambda: (120, 120)
        self.restore("balanced", "keep")
        self.turbo["apply"].assert_not_called()
        self.control["apply"].assert_not_called()

    def test_no_retry_after_write_error(self):
        self.control["apply"].side_effect = OSError("readback")
        with self.assertRaises(RuntimeError):
            self.restore()
        self.control["apply"].assert_called_once()

    def test_timeout(self):
        self.control["limits"] = lambda: (45, 135)
        with self.assertRaisesRegex(RuntimeError, "timeout"):
            self.restore()
        self.turbo["apply"].assert_called_once()
        self.control["apply"].assert_not_called()
