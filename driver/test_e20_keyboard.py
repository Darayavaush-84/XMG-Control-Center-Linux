"""Simulate boot with a private power supply and no access to real HID nodes."""
import os
from pathlib import Path
import runpy
import tempfile
import unittest
from unittest.mock import Mock, patch
from xml.etree import ElementTree

import e20_boot as boot
import e20_keyboard as kb


class BootKeyboard(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        for name in ("AC", "CONFIG", "ACCOUNT"):
            self.enterContext(patch.object(kb, name, self.root / name))
        self.enterContext(patch.object(kb, "ROOT", self.root))
        self.timer = self.root / "xmg_keyboard_keepawake"
        self.timer.write_text("on")
        kb.AC.write_text("1")
        kb.ACCOUNT.write_text("1000:test\n")
        self.opts = ["1", "rgb", "255", "255", "255", "50"]
        self.ite = runpy.run_path(str(Path(__file__).parents[1] / "src/ite_lights.py"))
        self.ite["open_lights"] = Mock(return_value=10001)
        self.ite["operate"] = Mock(return_value=bytes.fromhex("88 00 05 05 00 08 01 00"))
        self.ite["apply_checked"] = Mock()
        self.bar = {"attribute": lambda: self.root / "xmg_lightbar"}
        self.sleep = self.enterContext(patch.object(kb.time, "sleep"))

    def run_boot(self, args=None):
        with patch.object(kb, "load", return_value=args or self.opts), patch.object(kb.os, "close") as close:
            kb.apply(self.ite, self.bar)
            if self.ite["open_lights"].called:
                close.assert_called_once_with(10001)

    def test_supply_matrix(self):
        for ac in ("0", "1"):
            for timer in ("off", "on"):
                for battery in ("0", "1"):
                    kb.AC.write_text(ac)
                    self.timer.write_text(timer)
                    self.ite["open_lights"].reset_mock()
                    self.ite["operate"].reset_mock()
                    self.ite["apply_checked"].reset_mock()
                    self.run_boot([battery, *self.opts[1:]])
                    allowed = timer == "on" if ac == "1" else battery == "1"
                    self.assertEqual(self.ite["open_lights"].called, allowed)
                    self.assertEqual(self.ite["apply_checked"].call_count, 1 if allowed else 0)
                    if allowed:
                        self.ite["apply_checked"].assert_called_once_with(10001, self.ite["operate"].return_value, self.opts[1:])

    def test_timer_error_or_unknown_supply_never_opens_usb(self):
        for path, value in [(self.timer, "error"), (kb.AC, "unknown")]:
            old = path.read_text()
            path.write_text(value)
            with self.assertRaises(ValueError):
                self.run_boot()
            path.write_text(old)
        self.ite["open_lights"].assert_not_called()

    def test_recheck_before_write(self):
        def change(*_):
            kb.AC.write_text("0")
            return bytes(8)
        self.ite["operate"].side_effect = change
        with self.assertRaises(RuntimeError):
            self.run_boot()
        self.ite["operate"].assert_called_once_with(10001, ["boot-read"])
        self.ite["apply_checked"].assert_not_called()

    def test_off_is_preserved_including_timer_hint(self):
        self.run_boot(["1", "level", "0"])
        self.ite["operate"].assert_called_once_with(10001, ["boot-read"])
        self.ite["apply_checked"].assert_not_called()
        self.assertEqual((self.root / "xmg_keyboard_hint").read_text(), "dark\n")
        self.ite["operate"].return_value = bytes.fromhex("88 02 33 00 32 00 00 00")
        self.run_boot(["0", "level", "0"])
        self.ite["apply_checked"].assert_called_once_with(10001, self.ite["operate"].return_value, ["off"])

    def test_retries_discovery_but_not_an_unconfirmed_write(self):
        self.ite["open_lights"].side_effect = [FileNotFoundError(), RuntimeError(), 10001]
        self.ite["apply_checked"].side_effect = OSError("no reply")
        with self.assertRaisesRegex(OSError, "no reply"):
            self.run_boot()
        self.ite["apply_checked"].assert_called_once()
        self.assertEqual(self.sleep.call_count, 2)

    def test_boot_uses_real_ite_protocol_with_simulated_usb(self):
        ite = runpy.run_path(str(Path(__file__).parents[1] / "src/ite_lights.py"))
        self.ite.update(operate=ite["operate"], apply_checked=ite["apply_checked"])
        for source in ("0", "1"):
            kb.AC.write_text(source)
            for report in ("88 00 05 05 00 08 01 00", "88 00 05 f0 24 08 01 00"):
                read = Mock(side_effect=[bytes.fromhex(report),
                                         bytes.fromhex("88 02 33 00 32 00 00 00")])
                feature = Mock()
                with self.subTest(source=source, report=report), \
                        patch.dict(ite["operate"].__globals__, effect=read, feature=feature), \
                        patch.object(os, "write", return_value=65) as write:
                    self.run_boot()
                self.assertEqual(read.call_count, 2)
                self.assertEqual(write.call_count, 6)
                self.assertEqual(feature.call_count, 7)
                self.assertEqual(feature.call_args_list[0].args, (10001, 8, 2, 51, 0, 50, 0, 0, 0))

    def test_level_effect_and_colour_validation(self):
        for args in [self.opts, ["0", "level", "0"], ["1", "level", "50"],
                     ["1", "effect", "3", "17", "5", "0", "2"]]:
            kb.validate(args, self.ite)
        for args in [[], ["1", "level", "51"], ["2", "level", "5"], ["1", "level", "-1"],
                     ["1", "level", "5\n"], ["1", "level", "5", "extra"],
                     ["1", "rgb", "256", "0", "0", "1"], ["1", "read", "1"],
                     ["1", "rgb", "0", "0", "0", "0"], ["1", "effect", "3", "17", "5", "8", "2"]]:
            with self.assertRaises(ValueError):
                kb.validate(args, self.ite)

    def test_preset_is_atomic_and_bound_to_account(self):
        with patch.dict(os.environ, PKEXEC_UID="1000"), patch.object(
                kb.runpy, "run_path", side_effect=[self.ite, {"check_machine": Mock()}, self.ite]):
            kb.save(self.opts)
            with self.assertRaises(ValueError):
                kb.save(["1", "level", "51"])
        self.assertEqual(kb.CONFIG.stat().st_mode & 0o777, 0o644)
        self.assertEqual(kb.CONFIG.read_text(), "v1 1000 1 rgb 255 255 255 50\n")
        with patch.object(kb, "checked", lambda path: path.read_text()):
            self.assertEqual(kb.load(self.ite), self.opts)
            kb.ACCOUNT.write_text("1001:other\n")
            with self.assertRaises(ValueError):
                kb.load(self.ite)
        kb.CONFIG.chmod(0o666)
        with self.assertRaises(ValueError):
            kb.load(self.ite)
        kb.save(["disable"])
        self.assertFalse(kb.CONFIG.exists())

    def test_session_can_only_save_and_never_run_boot(self):
        policy = ElementTree.parse(Path(__file__).with_name("local.xmg.e20.keyboard.policy"))
        self.assertEqual([x.text for x in policy.findall("action/defaults/*")], ["no", "no", "yes"])
        self.assertEqual(policy.findtext("action/annotate"), "/usr/lib/xmg-control-center/e20-keyboard")
        with patch.object(os, "geteuid", return_value=0), patch.object(
                runpy, "run_path", return_value={"authorized": lambda: False}):
            self.assertEqual(kb.main(self.opts), 2)
            self.assertEqual(kb.main(["disable"]), 2)
        check, apply = Mock(), Mock()
        with patch.object(os, "geteuid", return_value=0), patch.object(
                runpy, "run_path", side_effect=[{"check_machine": check}, {"apply": apply}, self.ite, self.bar]):
            self.assertEqual(boot.main(["keyboard"]), 0)
        check.assert_called_once()
        apply.assert_called_once_with(self.ite, self.bar)
