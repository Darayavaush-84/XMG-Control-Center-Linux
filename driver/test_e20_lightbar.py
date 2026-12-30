import os
import unittest
import xml.etree.ElementTree as ET
from pathlib import Path
from unittest.mock import patch

import e20_lightbar as bar


class TestLightbar(unittest.TestCase):
    def setUp(self):
        self.enterContext(patch.dict(os.environ, {"PKEXEC_UID": "1000"}, clear=True))
        self.enterContext(patch.object(bar.os, "geteuid", return_value=0))
        self.user = self.enterContext(patch.object(bar.pwd, "getpwuid"))
        self.user.return_value.pw_name = "example"
        self.conf = self.enterContext(patch.object(bar, "open_config"))
        self.conf.return_value.__enter__.return_value.read.return_value = "1000:example\n"
        self.st = self.enterContext(patch("os.fstat")).return_value
        self.st.st_uid = 0
        self.st.st_mode = 0o100644
        self.ac = self.enterContext(patch.object(bar, "AC"))
        self.ac.read_text.return_value = "1"
        self.node = self.enterContext(patch.object(bar, "attribute")).return_value
        self.open = self.enterContext(patch.object(bar.os, "open", return_value=34))
        self.close = self.enterContext(patch.object(bar.os, "close"))
        self.write = self.enterContext(
            patch.object(bar.os, "write", side_effect=lambda fd, b: len(b))
        )

    def test_on_off(self):
        for start, target in (("on", "off"), ("off", "on")):
            self.node.read_text.side_effect = [start, target]
            self.assertEqual(bar.main([target]), 0)
            self.write.assert_called_once_with(34, (target + "\n").encode())
            self.write.reset_mock()
        self.assertEqual(self.close.call_count, 2)

    def test_reject_other_commands(self):
        for bad in (
            [],
            ["off", "on"],
            ["auto"],
            ["boost"],
            ["balanced"],
            ["on\n"],
            ["--help"],
            ["1"],
            ["../xmg_command"],
            ["0x748"],
        ):
            self.assertEqual(bar.main(bad), 2)
        self.open.assert_not_called()

    def test_identity(self):
        with patch.dict(os.environ, {}, clear=True):
            self.assertEqual(bar.main(["off"]), 2)
        with patch.dict(os.environ, {"PKEXEC_UID": "1001"}):
            self.assertEqual(bar.main(["off"]), 2)
        with patch.object(bar.os, "geteuid", return_value=1000):
            self.assertEqual(bar.main(["off"]), 2)
        self.user.return_value.pw_name = "other"
        self.assertEqual(bar.main(["on"]), 2)
        self.open.assert_not_called()

    def test_battery_unknown_and_same_state(self):
        self.ac.read_text.return_value = "0"
        self.assertEqual(bar.main(["on"]), 3)
        self.ac.read_text.return_value = "1"
        self.node.read_text.side_effect = ["invalid", "on"]
        self.assertEqual(bar.main(["on"]), 3)
        self.assertEqual(bar.main(["on"]), 0)
        self.open.assert_not_called()

    def test_unconfirmed(self):
        self.node.read_text.return_value = "on"
        self.assertEqual(bar.main(["off"]), 6)
        self.write.side_effect = OSError()
        self.assertEqual(bar.main(["off"]), 6)
        self.assertEqual(self.close.call_count, 2)

    def test_config(self):
        for uid in ("0", "bogus", "01000", "-1"):
            with patch.dict(os.environ, {"PKEXEC_UID": uid}):
                self.assertFalse(bar.authorized())
        with patch.dict(os.environ, {"PKEXEC_UID": "1201"}):
            self.conf.return_value.__enter__.return_value.read.return_value = "1201:example\n"
            self.assertTrue(bar.authorized())
            self.st.st_mode = 0o100666
            self.assertFalse(bar.authorized())
            self.st.st_mode = 0o100644
            self.st.st_uid = 1201
            self.assertFalse(bar.authorized())

    def test_hint_only_when_the_new_timer_is_enabled(self):
        module = self.enterContext(patch.object(bar, "MODULE"))
        version = (module / "version").read_text
        hint = self.node.with_name.return_value
        keep = hint.with_name.return_value
        version.return_value = "0.2.1"
        self.assertEqual(bar.main(["keyboard:dark"]), 3)
        version.return_value = "0.3.1"
        for state in ("off", "error", "readonly", "unknown"):
            keep.read_text.return_value = state
            self.assertEqual(bar.main(["keyboard:normal"]), 3)
        self.open.assert_not_called()
        keep.read_text.return_value = "on"
        for start, target in (("normal", "dark"), ("dark", "normal")):
            hint.read_text.side_effect = [start, target]
            self.assertEqual(bar.main(["keyboard:" + target]), 0)
            self.node.with_name.assert_called_with("xmg_keyboard_hint")
            hint.with_name.assert_called_with("xmg_keyboard_keepawake")
            self.assertEqual(self.open.call_args[0][0], hint)
            self.write.assert_called_once_with(34, (target + "\n").encode())
            self.write.reset_mock()

    def test_hints_cannot_grant_timer_access_or_be_sent_by_other_users(self):
        for name in ("keyboard:on", "keyboard:off", "keyboard:normal\\n", "normal", "dark"):
            self.assertEqual(bar.main([name]), 2)
        with patch.object(bar, "authorized", return_value=False):
            self.assertEqual(bar.main(["keyboard:dark"]), 2)
            self.assertEqual(bar.main(["keyboard:normal"]), 2)
        self.open.assert_not_called()

    def test_scope(self):
        policy = ET.parse(Path(__file__).with_name("local.xmg.e20.lightbar.policy"))
        (action,) = policy.findall("action")
        self.assertEqual(action.get("id"), "local.xmg.e20.lightbar")
        (path,) = action.findall("annotate")
        self.assertEqual(path.get("key"), "org.freedesktop.policykit.exec.path")
        self.assertEqual(path.text, "/usr/lib/xmg-control-center/e20-lightbar")
        self.assertEqual(
            {e.tag: e.text for e in action.find("defaults")},
            {"allow_active": "yes", "allow_inactive": "no", "allow_any": "no"},
        )
