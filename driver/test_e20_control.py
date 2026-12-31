import errno
import unittest
from unittest.mock import patch

import e20_control as ed


class TestAdapter(unittest.TestCase):
    def setUp(self):
        self.mode = "balanced"
        self.fan = "auto"
        self.access = "rw"
        self.ac = True
        self.commands = []
        self.power = ed.PROFILES["balanced"]
        self.follow = True
        self.node = ed.Path("/test")
        for name, call in (
            ("device", lambda: self.node),
            ("online", lambda: self.ac),
            ("limits", lambda: self.power),
            ("read", self.status),
            ("issue", self.issue),
        ):
            self.enterContext(patch.object(ed, name, call))
        self.enterContext(patch.object(ed.time, "sleep", lambda _: None))

    def status(self, path):
        self.assertEqual(path, self.node / "xmg_status")
        return f"{self.mode} {self.fan} {self.access}"

    def issue(self, node, cmd, expected):
        self.assertEqual(self.mode, expected)
        self.assertEqual(node, self.node)
        self.commands.append(cmd)
        if cmd in ed.PROFILES:
            self.mode = cmd
            if self.follow:
                self.power = ed.PROFILES[cmd]
        else:
            self.fan = cmd

    def test_profile_cycle(self):
        for command in ["enthusiast", "overboost", "balanced"]:
            self.assertEqual(ed.apply(command, self.mode), 0)
        self.assertEqual(self.commands, ["enthusiast", "overboost", "balanced"])

    def test_access_and_untrusted_arguments(self):
        for invalid in ("", "mode", "/tmp/file", "balanced\n", "0x751", "boost --always"):
            self.assertEqual(ed.apply(invalid, self.mode), 2)
            self.assertEqual(ed.apply("boost", invalid), 2)
        self.assertEqual(ed.apply("boost", "balanced"), 2)
        self.assertEqual(ed.apply("enthusiast", "overboost"), 3)
        self.access = "ro"
        self.assertEqual(ed.apply("overboost", self.mode), 3)
        self.assertFalse(self.commands)

    def test_no_changes_on_battery_or_power_mismatch(self):
        self.power = ed.PROFILES["overboost"]
        self.assertEqual(ed.apply("enthusiast", self.mode), 4)
        self.power = ed.PROFILES[self.mode]
        self.ac = False
        self.assertEqual(ed.apply("enthusiast", self.mode), 3)
        self.assertFalse(self.commands)

    def test_auto_can_release_only_our_boost_even_on_battery(self):
        self.ac = False
        self.fan = "external"
        self.assertEqual(ed.apply("auto", self.mode), 3)
        self.fan = "boost"
        self.assertEqual(ed.apply("auto", self.mode), 0)
        self.assertEqual(ed.apply("auto", self.mode), 0)
        self.assertEqual(self.commands, ["auto"])

    def test_rollback_unconfirmed_limits(self):
        self.follow = False
        self.assertEqual(ed.apply("enthusiast", self.mode), 5)
        self.assertEqual(self.commands, ["enthusiast", "balanced"])

    def test_physical_change_wins(self):
        def changed(node, mode):
            self.mode = "overboost"
            return False
        with patch.object(ed, "steady", changed):
            self.assertEqual(ed.apply("enthusiast", self.mode), 6)
        self.assertEqual(self.commands, ["enthusiast"])

    def test_transient_key_then_target_reappears_cannot_trigger_rollback(self):
        for lag in (False, True):
            with self.subTest(lag=lag):
                self.mode = "balanced"
                self.power = ed.PROFILES[self.mode]
                self.commands.clear()
                self.follow = not lag
                with patch.object(ed, "read", side_effect=[
                    "balanced auto rw", "balanced auto rw", "overboost auto rw",
                    "enthusiast auto rw",
                ]) as reads:
                    self.assertEqual(ed.apply("enthusiast", "balanced"), 6)
                    self.assertEqual(reads.call_count, 3)
                self.assertEqual(self.commands, ["enthusiast"])

    def test_no_profile_switch_during_boost(self):
        self.fan = "boost"
        self.assertEqual(ed.apply("overboost", self.mode), 3)
        self.assertFalse(self.commands)

    def test_reject_stale_profile_between_checks(self):
        with patch.object(ed, "read", side_effect=["balanced auto rw", "enthusiast auto rw"]):
            self.assertEqual(ed.apply("overboost", "balanced"), 3)
        self.assertFalse(self.commands)

    def test_idempotent(self):
        self.assertEqual(ed.apply("balanced", "balanced"), 0)
        self.assertFalse(self.commands)


    def test_unplug_while_confirming_does_not_report_success_or_reverse_on_battery(self):
        def unplug(node, command, expected):
            self.issue(node, command, expected)
            self.ac = False
        with patch.object(ed, "issue", unplug):
            self.assertEqual(ed.apply("enthusiast", "balanced"), 6)
        self.assertFalse(self.ac)
        self.assertEqual(self.commands, ["enthusiast"])

    def test_last_power_read_cannot_hide_a_later_hardware_selection(self):
        reads = 0

        def changed():
            nonlocal reads
            reads += 1
            if reads == 4:
                self.mode = "overboost"
            return self.power
        with patch.object(ed, "limits", changed):
            self.assertEqual(ed.apply("enthusiast", "balanced"), 6)
        self.assertEqual(self.mode, "overboost")
        self.assertEqual(self.commands, ["enthusiast"])

    def test_auto_rejects_an_unknown_mode_even_when_the_suffix_is_valid(self):
        self.mode = "not-valid"
        self.assertEqual(ed.apply("auto", "balanced"), 3)
        self.assertFalse(self.commands)

    def test_still_automatic_on_checked_release_after_key_change(self):
        self.fan = "boost"
        self.mode = "enthusiast"
        with patch.object(ed, "read", side_effect=["enthusiast boost rw", "bad auto rw"]):
            self.assertEqual(ed.apply("auto", "enthusiast"), 6)
        self.assertEqual(self.commands, ["auto"])


class TestWireProtocol(unittest.TestCase):
    def setUp(self):
        self.node = ed.Path("/test")
        self.enterContext(patch.object(ed, "device", return_value=self.node))
        self.enterContext(patch.object(ed, "online", return_value=True))
        self.enterContext(patch.object(ed.os, "geteuid", return_value=0))
        self.open = self.enterContext(patch.object(ed.os, "open", return_value=77))
        self.write = self.enterContext(patch.object(ed.os, "write", side_effect=lambda fd, b: len(b)))
        self.close = self.enterContext(patch.object(ed.os, "close"))
        self.mode = "balanced"
        self.version = "0.3.1"
        self.read = self.enterContext(patch.object(ed, "read", side_effect=self.status))
        self.enterContext(patch.object(ed, "limits", return_value=ed.PROFILES["balanced"]))

    def status(self, path):
        if path == ed.MODULE / "version":
            return self.version
        self.assertEqual(path, self.node / "xmg_status")
        return f"{self.mode} auto rw"

    def test_battery_is_explicit_and_never_retried(self):
        args = ["overboost", "balanced", "battery"]
        with patch.object(ed, "battery_ready", return_value=True):
            self.assertEqual(ed.main(args), 3)
            self.write.assert_not_called()
            self.version = "0.4.0"
            self.assertEqual(ed.main(args), 6)
            self.write.assert_called_once_with(77, b"battery:balanced:overboost\n")
            self.write.reset_mock()
            def apply_once(fd, data):
                self.mode = "overboost"
                return len(data)
            self.write.side_effect = apply_once
            self.assertEqual(ed.main(args), 0)
            self.assertEqual(self.write.call_count, 1)
            self.mode = "balanced"
            with patch.object(ed, "battery_ready", side_effect=[True, True, False]):
                self.assertEqual(ed.main(args), 6)
            self.assertEqual(self.write.call_count, 2)
        for wrong in ("auto", "boost", ""):
            self.assertEqual(ed.main([wrong, "balanced", "battery"]), 2)

    def test_battery_supply_and_envelope(self):
        for version, ac, watts, ok in [("0.4.0", "0", 50, True), ("0.3.1", "0", 50, False),
                                       ("0.4.0", "1", 50, False), ("0.4.0", "", 50, False),
                                       ("0.4.0", "0", 45, False)]:
            with patch.object(ed, "read", side_effect=[version, "Mains", ac]), \
                 patch.object(ed, "limits", return_value=(watts*1000000, 50000000)):
                self.assertEqual(ed.battery_ready(), ok)

    def test_only_new_driver_receives_expected_and_target(self):
        for v in ed.DRIVER_VERSIONS:
            self.version = v
            ed.issue(self.node, "enthusiast", "balanced")
            payload = b"balanced:enthusiast\n" if v in ("0.3.0", "0.3.1", "0.4.0") else b"enthusiast\n"
            self.write.assert_called_once_with(77, payload)
            self.close.assert_called_once_with(77)
            self.write.reset_mock()
            self.close.reset_mock()

    def test_no_boost_even_with_an_old_module(self):
        for v in ed.DRIVER_VERSIONS:
            self.version = v
            with self.assertRaises(ValueError):
                ed.issue(self.node, "boost", "enthusiast")
            self.assertEqual(ed.main(["boost", "enthusiast"]), 2)
        self.open.assert_not_called()

    def test_auto_only_cancels_an_old_owned_boost(self):
        with self.assertRaises(ValueError):
            ed.issue(self.node, "auto", "enthusiast")
        self.open.assert_not_called()
        self.version = "0.2.1"
        self.read.side_effect = ["0.2.1", "enthusiast boost rw"]
        ed.issue(self.node, "auto", "enthusiast")
        self.write.assert_called_once_with(77, b"auto\n")

    def test_intervening_key_during_open_prevents_both_protocols(self):
        for v in ed.DRIVER_VERSIONS:
            self.version = v
            self.mode = "balanced"
            def changed(*unused):
                self.mode = "overboost"
                return 77
            self.open.side_effect = changed
            self.assertEqual(ed.main(["enthusiast", "balanced"]), 3)
        self.assertEqual(self.close.call_count, len(ed.DRIVER_VERSIONS))
        self.write.assert_not_called()

    def test_rollback_is_guarded_with_the_forward_target(self):
        def issued(fd, data):
            self.mode = data.decode().strip().split(":")[1]
            return len(data)
        self.write.side_effect = issued
        with patch.object(ed, "steady", side_effect=[False, True]):
            self.assertEqual(ed.main(["enthusiast", "balanced"]), 5)
        self.assertEqual([args[0][1] for args in self.write.call_args_list],
                         [b"balanced:enthusiast\n", b"enthusiast:balanced\n"])

    def test_key_just_before_rollback_is_preserved(self):
        def opened(*unused):
            if self.open.call_count == 2:
                self.mode = "overboost"
            return 77
        def unconfirmed(*unused):
            self.mode = "enthusiast"
            return False
        self.open.side_effect = opened
        with patch.object(ed, "steady", unconfirmed):
            self.assertEqual(ed.main(["enthusiast", "balanced"]), 3)
        self.write.assert_called_once_with(77, b"balanced:enthusiast\n")
        self.assertEqual(self.mode, "overboost")

    def test_stale_failed_or_partial_write_never_retries(self):
        for code, result in ((errno.EBUSY, 3), (errno.EAGAIN, 3), (errno.ENODEV, 3),
                             (errno.EIO, 6), (errno.EINVAL, 6), (None, 6)):
            self.write.reset_mock()
            self.write.side_effect = OSError(code, "error") if code else lambda *_: 1
            self.assertEqual(ed.main(["enthusiast", "balanced"]), result)
            self.write.assert_called_once_with(77, b"balanced:enthusiast\n")


if __name__ == "__main__":
    unittest.main()
