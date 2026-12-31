import os
import unittest
import xml.etree.ElementTree as ET
from pathlib import Path
from unittest.mock import patch

import e20_profile as ep


class TestProfile(unittest.TestCase):
    def setUp(self):
        self.enterContext(patch.dict(os.environ, {"PKEXEC_UID": "1000"}, clear=True))
        self.enterContext(patch.object(ep.os, "geteuid", return_value=0))
        self.user = self.enterContext(patch.object(ep.pwd, "getpwuid"))
        self.user.return_value.pw_name = "example"
        self.conf = self.enterContext(patch.object(ep, "open_config"))
        self.conf.return_value.__enter__.return_value.read.return_value = "1000:example\n"
        self.st = self.enterContext(patch("os.fstat")).return_value
        self.st.st_uid = 0
        self.st.st_mode = 0o100644
        self.exec = self.enterContext(patch.object(ep.os, "execve"))
        self.open = self.enterContext(patch.object(ep, "open", create=True))
        self.open.return_value.__enter__.return_value.fileno.return_value = 10
        self.lock = self.enterContext(patch.object(ep.fcntl, "flock"))
        self.enterContext(patch.object(ep.os, "set_inheritable"))

    def test_exact_profiles_and_empty_environment(self):
        for old in ("balanced", "enthusiast", "overboost"):
            for new in ("balanced", "enthusiast", "overboost"):
                ep.main([new, old])
                self.exec.assert_called_once_with(ep.CONTROL, [ep.CONTROL, new, old], {})
                self.exec.reset_mock()

    def test_battery_is_a_separate_profile_request(self):
        args = ["enthusiast", "balanced", "battery"]
        ep.main(args)
        self.exec.assert_called_once_with(ep.CONTROL, [ep.CONTROL, *args], {})
        self.assertEqual(ep.main(["auto", "balanced", "battery"]), 2)

    def test_denies_fans_and_untrusted_arguments(self):
        for arg in ("auto", "boost", "", "balanced\n", "--help", "../e20-control",
                    "overboost boost", "enthusiast ", "0x751"):
            for args in ([arg, "balanced"], ["enthusiast", arg]):
                self.assertEqual(ep.main(args), 2)
        for args in ([], ["balanced"], ["balanced", "enthusiast", "boost"]):
            self.assertEqual(ep.main(args), 2)
        self.open.assert_not_called()
        self.exec.assert_not_called()

    def test_wrong_user_and_missing_authorization(self):
        args = ["balanced", "enthusiast"]
        with patch.object(ep.os, "geteuid", return_value=1000):
            self.assertEqual(ep.main(args), 2)
        with patch.dict(os.environ, {}, clear=True):
            self.assertEqual(ep.main(args), 2)
        with patch.dict(os.environ, {"PKEXEC_UID": "1001"}):
            self.assertEqual(ep.main(args), 2)
        self.user.return_value.pw_name = "other"
        self.assertEqual(ep.main(args), 2)
        self.open.assert_not_called()
        self.exec.assert_not_called()

    def test_no_concurrent_change(self):
        self.lock.side_effect = BlockingIOError
        self.assertEqual(ep.main(["balanced", "overboost"]), 3)
        self.exec.assert_not_called()

    def test_config(self):
        for uid in ("0", "bogus", "01000", "-1"):
            with patch.dict(os.environ, {"PKEXEC_UID": uid}):
                self.assertFalse(ep.authorized())
        with patch.dict(os.environ, {"PKEXEC_UID": "1201"}):
            self.conf.return_value.__enter__.return_value.read.return_value = "1201:example\n"
            self.assertTrue(ep.authorized())
            self.st.st_mode = 0o100666
            self.assertFalse(ep.authorized())
            self.st.st_mode = 0o100644
            self.st.st_uid = 1201
            self.assertFalse(ep.authorized())

    def test_scope(self):
        policy = ET.parse(Path(__file__).with_name("local.xmg.e20.profile.policy"))
        action, = policy.findall("action")
        self.assertEqual(action.get("id"), "local.xmg.e20.profile")
        path, = action.findall("annotate")
        self.assertEqual(path.get("key"), "org.freedesktop.policykit.exec.path")
        self.assertEqual(path.text, "/usr/lib/xmg-control-center/e20-profile")
        self.assertNotEqual(path.text, ep.CONTROL)
        self.assertEqual({e.tag: e.text for e in action.find("defaults")},
                         {"allow_active": "yes", "allow_inactive": "no", "allow_any": "no"})
