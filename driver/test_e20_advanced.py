import unittest
import tempfile
from pathlib import Path
from unittest.mock import patch
import e20_advanced as adv

TRIAL = "trial:1e1e28323c"


class ModuleVersions(unittest.TestCase):
    def test_device_allowlist_rejects_unknown_versions_and_ambiguous_devices(self):
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work)
            module = folder / "module"
            driver = folder / "driver"
            node = driver / (adv.GUID + "0")
            node.mkdir(parents=True)
            module.mkdir()
            (driver / "module").symlink_to(module)
            (node / "object_id").write_text("BC\n", encoding="ascii")
            (node / "instance_count").write_text("10\n", encoding="ascii")
            with patch.object(adv, "MODULE", module), patch.object(adv, "DRIVER", driver):
                for version in ("", "0.2", "0.2.0+1", "00.2.1", "0.2.2", "0.4.1", "1.0"):
                    (module / "version").write_text(version, encoding="ascii")
                    with self.assertRaises(ValueError):
                        adv.device()
                for version in ("0.2.0", "0.2.1", "0.3.0", "0.3.1", "0.4.0"):
                    (module / "version").write_text(version, encoding="ascii")
                    self.assertEqual(adv.device(), node)
                (driver / (adv.GUID + "1")).mkdir()
                with self.assertRaises(ValueError):
                    adv.device()


class Advanced(unittest.TestCase):
    def setUp(self):
        self.node = Path("/fixture")
        self.sent = []
        self.values = {
            "xmg_status": "balanced auto rw", "xmg_curve": "idle", "type": "Mains",
            "online": "1", "xmg_bar_style": "off 000000",
        }
        for target, fn in (("device", lambda: self.node), ("balanced", lambda: True),
                           ("read", lambda path: self.values[path.name]), ("issue", self.issue)):
            helper = patch.object(adv, target, fn)
            helper.start()
            self.addCleanup(helper.stop)

    def issue(self, path, command):
        self.assertIn(path, [self.node / "xmg_bar_style", self.node / "xmg_curve"])
        self.sent.append(command)
        self.values[path.name] = {TRIAL: "active 29 30 30 40 50 60", "restore": "idle",
                                  "rgb:241800": "fixed 241800", "rainbow": "sequence 241800"}[command]
        if path.name == "xmg_curve":
            self.values["xmg_status"] = ("balanced auto rw" if command == "restore"
                                         else "balanced curve rw")

    def test_keyboard_setting(self):
        with tempfile.TemporaryDirectory() as tmp:
            node = Path(tmp)
            attr = node / "xmg_keyboard_keepawake"
            attr.write_text("off")
            conf = node / "xmg-e20-keyboard.conf"
            self.node = node
            def issue(path, value):
                self.assertEqual(path, attr)
                path.write_text(value)
            with (patch.object(adv, "KEEP_FILE", conf),
                  patch.object(adv, "read", lambda path: path.read_text().strip()),
                  patch.object(adv, "issue", issue)):
                self.assertEqual(adv.apply("keyboard:on"), 0)
                self.assertEqual(attr.read_text(), "on")
                self.assertEqual(conf.read_text(), adv.KEEP_OPTION)
                with patch.object(adv, "keep_configured", return_value=True):
                    self.assertEqual(adv.apply("keyboard:off"), 0)
                self.assertFalse(conf.exists())
                self.assertEqual(attr.read_text(), "off")
                with patch.object(adv.os, "link", side_effect=OSError()):
                    with self.assertRaises(OSError):
                        adv.apply("keyboard:on")
                self.assertEqual(attr.read_text(), "off")
                self.assertFalse(conf.exists())
                conf.write_text("other")
                with self.assertRaises(ValueError):
                    adv.apply("keyboard:on")
                self.assertEqual(conf.read_text(), "other")
                self.assertEqual(attr.read_text(), "off")
                conf.unlink()
                conf.symlink_to(attr)
                with self.assertRaises(ValueError):
                    adv.apply("keyboard:on")
                self.assertEqual(attr.read_text(), "off")

    def test_strict_commands(self):
        for command in ["keyboard:1", "keyboard:on\n", "keyboard:OFF", "", "boost", "on", "auto", "power-saver", "rainbow\n", "restore ",
                        "trial:", TRIAL + "ab", "trial:1e1e28323b", "trial:1f1e28323c",
                        "trial:1e1e283242", "trial:1e1e1e283c", "rgb:ff0000", "rgb:000000",
                        "rgb:000025", "rgb:240000\n", "rgb:2400000", "rgb:0g0000", "/sys"]:
            self.assertEqual(adv.apply(command), 2)
        self.assertEqual(self.sent, [])

    def test_no_root(self):
        with patch.object(adv.os, "geteuid", return_value=1000):
            self.assertEqual(adv.main([TRIAL]), 2)
        with patch.object(adv.os, "geteuid", return_value=0):
            self.assertEqual(adv.main(["restore", TRIAL]), 2)
        self.assertFalse(self.sent)

    def test_restore_even_on_battery(self):
        self.assertEqual(adv.apply(TRIAL), 0)
        self.assertEqual(adv.apply(TRIAL), 3)
        self.values["online"] = "0"
        self.assertEqual(adv.apply("restore"), 0)
        self.assertEqual(adv.apply("rainbow"), 3)
        self.assertEqual(adv.apply(TRIAL), 3)
        self.assertEqual(self.sent, [TRIAL, "restore"])

    def test_expired_before_authorization_sends_no_second_restore(self):
        self.assertEqual(adv.apply("restore"), 0)
        self.assertEqual(self.sent, [])

    def test_recovery_with_failed_readback_still_issues_stop(self):
        self.values["xmg_curve"] = "recovering"
        with patch.object(adv, "read", side_effect=[OSError(), "idle"]):
            self.assertEqual(adv.apply("restore"), 0)
        self.assertEqual(self.sent, ["restore"])

    def test_live_curve_must_survive_the_full_confirmation(self):
        for state in ("idle", "active 30 30 30 40 50 60", "active 29 30 30 40 51 60",
                      "active +1 30 30 40 50 60", "recovering"):
            self.sent.clear()
            self.values.update(xmg_curve="idle", xmg_status="balanced auto rw")
            def balanced():
                if self.sent:
                    self.values["xmg_curve"] = state
                return True
            with patch.object(adv, "balanced", balanced):
                self.assertEqual(adv.apply(TRIAL), 6, state)
            self.assertEqual(self.sent, [TRIAL] if state == "idle" else [TRIAL, "restore"])

    def test_unplug_while_confirming(self):
        def balanced():
            if self.sent:
                self.values["online"] = "0"
            return True
        with patch.object(adv, "balanced", balanced):
            self.assertEqual(adv.apply(TRIAL), 6)
        self.assertEqual(self.sent, [TRIAL, "restore"])

    def test_enhanced_levels_are_verified_exactly(self):
        def issue(path, command):
            self.assertEqual(path, self.node / "xmg_curve")
            self.assertEqual(command, "trial:2328323c41")
            self.values.update(xmg_curve="active 29 35 40 50 60 65", xmg_status="balanced curve rw")
        with patch.object(adv, "issue", issue):
            self.assertEqual(adv.apply("trial:2328323c41"), 0)

    def test_readback_undo(self):
        with patch.object(adv, "balanced", side_effect=[True, True, False]):
            self.assertEqual(adv.apply(TRIAL), 6)
        self.assertEqual(self.sent, [TRIAL, "restore"])
        self.assertEqual(self.values["xmg_curve"], "idle")

    def test_rejected_store_leaves_other_request_alone(self):
        with patch.object(adv, "issue", side_effect=OSError()) as issue:
            with self.assertRaises(OSError):
                adv.apply(TRIAL)
            issue.assert_called_once_with(self.node / "xmg_curve", TRIAL)

    def test_guard(self):
        for value in ["balanced auto ro", "unknown auto rw", "enthusiast boost rw",
                      "balanced external rw", "balanced curve rw"]:
            self.values["xmg_status"] = value
            self.assertEqual(adv.apply(TRIAL), 3)
            self.assertEqual(adv.apply("rainbow"), 3)
        for value in ["overboost", "enthusiast"]:
            self.values["xmg_status"] = value + " auto rw"
            self.assertEqual(adv.apply(TRIAL), 4)
        self.values["xmg_status"] = "balanced auto rw"
        with patch.object(adv, "balanced", return_value=False):
            self.assertEqual(adv.apply(TRIAL), 4)
        self.assertFalse(self.sent)

    def test_rgb(self):
        self.assertEqual(adv.apply("rgb:241800"), 0)
        self.assertEqual(adv.apply("rainbow"), 0)
        self.assertEqual(self.sent, ["rgb:241800", "rainbow"])

    def test_no_passwordless_policy(self):
        for file in Path(__file__).parent.glob("*.policy"):
            self.assertNotIn("e20-advanced", file.read_text())
