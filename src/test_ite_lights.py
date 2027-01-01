"""Prove del protocollo in memoria, senza dispositivi reali."""

import json
import unittest
from unittest.mock import call, patch

import ite_lights as lights

IDLE = bytes((136, 3, 5, 5, 0, 8, 1, 0))
STATIC = bytes((136, 2, 51, 0, 19, 0, 0, 0))
RAINBOW = bytes.fromhex("88 00 05 05 24 08 01 00")
WAKE_DARK = bytes.fromhex("88 00 05 05 00 08 01 00")
WHITE = bytes.fromhex("88 02 33 00 32 00 00 00")


class KeyboardTest(unittest.TestCase):
    def test_feature_framing_keeps_the_exact_eight_lighting_bytes(self):
        def feature_reply(_fd, _request, packet):
            packet[:len(reply)] = reply
            return len(reply)

        with (
            patch.object(lights, "feature") as query,
            patch.object(lights.fcntl, "ioctl", side_effect=feature_reply),
        ):
            for reply in (WAKE_DARK, b"\x00" + WAKE_DARK):
                self.assertEqual(lights.effect(-1), WAKE_DARK)
            for reply in (WAKE_DARK[:7], WAKE_DARK + b"\x00", b"\x01" + WAKE_DARK):
                with self.assertRaises(OSError):
                    lights.operate(-1, ["resume", "50"])
            self.assertEqual(query.call_args_list, [call(-1, 136)] * 5)

    def test_all_positive_startup_levels_are_left_alone(self):
        with (
            patch.object(lights, "effect") as read,
            patch.object(lights, "feature") as send,
            patch.object(lights.os, "write") as write,
        ):
            for level in range(1, 51):
                report = RAINBOW[:4] + bytes([level]) + RAINBOW[5:]
                read.return_value = report
                self.assertEqual(lights.operate(-1, ["read"]), report)
                for op in ("resume", "resume-battery"):
                    args = [op, "50", "rgb", "255", "255", "255"]
                    self.assertEqual(lights.operate(-1, args), report)
            send.assert_not_called()
            write.assert_not_called()

    def test_only_brightness_can_vary_in_zero_control_report(self):
        for observed in (RAINBOW, WAKE_DARK):
            for i, current in enumerate(observed):
                for value in range(256):
                    if value == current:
                        continue
                    report = observed[:i] + bytes([value]) + observed[i+1:]
                    if (i == 4 and value <= 50) or (i == 1 and value in (1, 2, 3)):
                        self.assertEqual(lights.validate(report, initial=True), report)
                    else:
                        with self.assertRaises(OSError):
                            lights.validate(report, initial=True)

    def test_cold_start_is_exact_and_boot_only(self):
        cold = bytes.fromhex("88 00 05 f0 24 08 01 00")
        with patch.object(lights, "effect", return_value=cold) as read, patch.object(lights, "feature") as send:
            self.assertEqual(lights.operate(-1, ["boot-read"]), cold)
            for args in (["read"], ["level", "36"], ["manual-level", "50", "rgb", "255", "255", "255"],
                         ["resume", "50"], ["off"]):
                with self.assertRaises(OSError):
                    lights.operate(-1, args)
            with self.assertRaises(OSError):
                lights.validate(cold)
            for i in (0, 2, 3, 4, 5, 6, 7):
                for v in range(256):
                    report = cold[:i] + bytes([v]) + cold[i+1:]
                    if report in (cold, RAINBOW):
                        continue
                    read.return_value = report
                    with self.assertRaises(OSError):
                        lights.operate(-1, ["boot-read"])
            send.assert_not_called()

    def test_manual_level_initializes_saved_style_only_after_reset(self):
        args = ["manual-level", "50", "rgb", "255", "255", "255"]
        for initial in (WAKE_DARK, bytes.fromhex("88 00 05 05 32 08 01 00"), STATIC):
            with (patch.object(lights, "effect", side_effect=[initial, WHITE]),
                  patch.object(lights, "feature") as feature,
                  patch.object(lights.os, "write", return_value=65) as rows,
                  patch.object(lights.time, "sleep")):
                self.assertEqual(lights.operate(-1, args), WHITE)
                if initial == STATIC:
                    feature.assert_called_once_with(-1, 9, 2, 50)
                    rows.assert_not_called()
                else:
                    self.assertEqual(feature.call_args_list[0], call(-1, 8, 2, 51, 0, 50, 0, 0, 0))
                    self.assertEqual(rows.call_count, 6)

    def test_manual_level_does_not_accept_reset_as_rgb_ack_or_retry(self):
        rejected = bytes.fromhex("88 00 05 05 32 08 01 00")
        with (patch.object(lights, "effect", side_effect=[WAKE_DARK, rejected]),
              patch.object(lights, "feature") as feature,
              patch.object(lights.os, "write", return_value=65) as rows,
              patch.object(lights.time, "sleep"), self.assertRaises(OSError)):
            lights.operate(-1, ["manual-level", "50", "rgb", "255", "255", "255"])
        self.assertEqual(feature.call_count, 7)
        self.assertEqual(rows.call_count, 6)

    def test_no_startup_level_can_confirm_a_write(self):
        for level in range(51):
            report = RAINBOW[:4] + bytes([level]) + RAINBOW[5:]
            with self.assertRaises(OSError) as exc:
                lights.validate(report)
            self.assertEqual(json.loads(str(exc.exception)),
                             {"after_write": True, "bytes": list(report)})

    def test_startup_brightness_out_of_range_is_never_actionable(self):
        with patch.object(lights, "effect") as read, patch.object(lights, "feature") as send:
            for n in range(51, 256):
                read.return_value = RAINBOW[:4] + bytes([n]) + RAINBOW[5:]
                with self.assertRaises(OSError):
                    lights.operate(-1, ["level", "25"])
            send.assert_not_called()

    def test_unknown_control_only_produces_a_diagnostic(self):
        with (
            patch.object(lights, "effect") as read,
            patch.object(lights, "feature") as send,
            patch.object(lights.os, "write") as write,
            patch.object(lights.Path, "read_text", return_value="1"),
        ):
            for code in range(4, 256):
                report = bytes([0x88, code]) + WAKE_DARK[2:]
                read.return_value = report
                for args in (["read"], ["level", "25"], ["rgb", "255", "255", "255", "50"],
                             ["resume", "50"], ["resume-battery", "50"], ["off"]):
                    with self.assertRaises(OSError) as exc:
                        lights.operate(-1, args)
                    self.assertEqual(json.loads(str(exc.exception)),
                                     {"after_write": False, "bytes": list(report)})
            send.assert_not_called()
            write.assert_not_called()

    def test_observed_resume_dark_report_is_initial_only(self):
        with patch.object(lights, "effect", return_value=WAKE_DARK), patch.object(
            lights, "feature"
        ) as send:
            self.assertEqual(lights.operate(-1, ["read"]), WAKE_DARK)
            send.assert_not_called()
        with self.assertRaises(OSError):
            lights.validate(WAKE_DARK)

    def test_replay_deep_wake_restores_confirmed_white(self):
        for operation, ac in (("resume", "1"), ("resume-battery", "0")):
            with (
                patch.object(lights.Path, "read_text", return_value=ac),
                patch.object(lights, "effect", side_effect=[WAKE_DARK, WHITE]),
                patch.object(lights, "feature") as feature,
                patch.object(lights.os, "write", return_value=65) as send,
                patch.object(lights.time, "sleep"),
            ):
                args = [operation, "50", "rgb", "255", "255", "255"]
                self.assertEqual(lights.operate(-1, args), WHITE)
                self.assertEqual(feature.call_args_list, [call(-1, 8, 2, 51, 0, 50, 0, 0, 0)]
                                 + [call(-1, 22, 0, row) for row in range(6)])
                self.assertEqual(send.call_args_list, [call(-1, bytes([0] + [255]*63 + [0]))]*6)

    def test_reset_can_restore_the_last_effect_instead_of_a_colour(self):
        wave = bytes.fromhex("88 03 03 04 12 00 02 00")
        with (
            patch.object(lights.Path, "read_text", return_value="0"),
            patch.object(lights, "effect", side_effect=[WAKE_DARK, wave]),
            patch.object(lights, "feature") as send,
            patch.object(lights.time, "sleep"),
        ):
            args = ["resume-battery", "18", "effect", "3", "4", "0", "2"]
            self.assertEqual(lights.operate(-1, args), wave)
            send.assert_called_once_with(-1, 8, 2, 3, 4, 18, 0, 2, 0)

    def test_reset_style_is_ignored_when_only_brightness_was_lost(self):
        normal_dark = bytes.fromhex("88 02 33 00 00 00 00 00")
        with (
            patch.object(lights.Path, "read_text", return_value="1"),
            patch.object(lights, "effect", side_effect=[normal_dark, WHITE]),
            patch.object(lights, "feature") as send,
            patch.object(lights.time, "sleep"),
        ):
            args = ["resume", "50", "rgb", "15", "26", "37"]
            self.assertEqual(lights.operate(-1, args), WHITE)
            send.assert_called_once_with(-1, 9, 2, 50)

    def test_reset_rechecks_light_and_power_under_lock(self):
        stopped = bytes.fromhex("88 01 05 05 00 08 01 00")
        for state, ac, op in (
            (WAKE_DARK, "0", "resume"), (WAKE_DARK, "1", "resume-battery"),
            (WAKE_DARK, "?", "resume"), (RAINBOW, "1", "resume"),
            (WHITE, "0", "resume-battery"), (stopped, "1", "resume"),
        ):
            with (
                self.subTest(state=state, ac=ac, op=op),
                patch.object(lights.Path, "read_text", return_value=ac),
                patch.object(lights, "effect", return_value=state),
                patch.object(lights, "feature") as send,
            ):
                args = [op, "50", "rgb", "255", "255", "255"]
                self.assertEqual(lights.operate(-1, args), state)
                send.assert_not_called()

    def test_reset_bad_request_never_changes_the_lights(self):
        with (
            patch.object(lights.Path, "read_text", return_value="1"),
            patch.object(lights, "effect", return_value=WAKE_DARK),
            patch.object(lights, "feature") as send,
        ):
            for args in (
                ["0", "rgb", "255", "255", "255"], ["51"], ["5", "off"],
                ["10", "rgb", "-1", "0", "0"], ["25", "effect", "3", "4", "0", "6"],
                ["25", "effect", "3", "4"], ["15", "rgb", "0", "0"],
            ):
                with self.subTest(args=args), self.assertRaises(ValueError):
                    lights.operate(-1, ["resume", *args])
            send.assert_not_called()

    def test_lost_or_invalid_reset_confirmation_never_repeats_a_write(self):
        for reply in (WAKE_DARK, RAINBOW, STATIC, OSError("lost")):
            with (
                self.subTest(reply=reply),
                patch.object(lights.Path, "read_text", return_value="1"),
                patch.object(lights, "effect", side_effect=[WAKE_DARK, reply]) as read,
                patch.object(lights, "feature") as feature,
                patch.object(lights.os, "write", return_value=65) as send,
                patch.object(lights.time, "sleep"),
            ):
                with self.assertRaises(OSError):
                    lights.operate(-1, ["resume", "50", "rgb", "255", "255", "255"])
                self.assertEqual((read.call_count, feature.call_count, send.call_count), (2, 7, 6))

    def test_restore_white_from_initial_rainbow(self):
        white = bytes.fromhex("88 02 33 00 32 00 00 00")
        with (
            patch.object(lights, "effect", side_effect=[RAINBOW, white]),
            patch.object(lights, "feature") as feature,
            patch.object(lights.os, "write", return_value=65) as send,
            patch.object(lights.time, "sleep"),
        ):
            result = lights.operate(-1, ["rgb", "255", "255", "255", "50"])
            self.assertEqual(result, white)
            self.assertEqual(feature.call_args_list, [call(-1, 8, 2, 51, 0, 50, 0, 0, 0)]
                             + [call(-1, 22, 0, row) for row in range(6)])
            self.assertEqual(send.call_args_list, [call(-1, bytes([0] + [255]*63 + [0]))]*6)

    def test_initial_rainbow_cannot_confirm_a_write(self):
        with (
            patch.object(lights, "effect", side_effect=[IDLE, RAINBOW]),
            patch.object(lights, "feature") as send,
            patch.object(lights.time, "sleep"),
        ):
            with self.assertRaises(OSError):
                lights.operate(-1, ["level", "36"])
            send.assert_called_once_with(-1, 9, 2, 36)

    def test_volatile_effects(self):
        for mode in (2, 3, 4, 5, 6, 9, 10, 14, 17):
            direction = 2 if mode == 3 else 0
            speed = 0 if mode == 5 else 5
            color = 0 if mode in (3, 5, 9) else 8
            expected = bytes((136, 3, mode, speed, 24, color, direction, 0))
            with (
                patch.object(lights, "effect", side_effect=[IDLE, expected]),
                patch.object(lights, "feature") as feature,
                patch.object(lights.time, "sleep"),
            ):
                args = ["effect", str(mode), "24", str(speed), str(color), str(direction)]
                self.assertEqual(lights.operate(-1, args), expected)
                feature.assert_called_once_with(-1, 8, 2, mode, speed, 24, color, direction, 0)

    def test_effect_guards(self):
        invalid = ((0, 20, 1, 1, 0), (3, 0, 1, 0, 1), (3, 51, 1, 0, 1),
                   (3, 20, 11, 0, 1), (3, 20, 1, 0, 5), (3, 20, 1, 0, 0),
                   (5, 20, 1, 0, 0), (5, 20, 0, 8, 0), (2, 20, 5, 9, 0),
                   (6, 20, 3, 7, 1), (3, 20, 1, 0, 2, 1))
        with patch.object(lights, "effect", return_value=IDLE), patch.object(lights, "feature") as send:
            for a in invalid:
                with self.assertRaises(ValueError):
                    lights.operate(-1, ["effect", *map(str, a)])
            send.assert_not_called()

    def test_unconfirmed_effect(self):
        with (
            patch.object(lights, "effect", return_value=IDLE),
            patch.object(lights, "feature"),
            patch.object(lights.time, "sleep"),
            self.assertRaises(OSError),
        ):
            lights.operate(-1, ["effect", "3", "24", "5", "0", "2"])

    def test_resume_only_writes_a_dark_ite_on_ac(self):
        for state,ac in [(STATIC,"1"),(IDLE,"0"),(IDLE,""),(bytes([136,1,51,0,0,0,0,0]),"1")]:
            with patch.object(lights.Path,"read_text",return_value=ac), patch.object(
                    lights,"effect",return_value=state),patch.object(lights,"feature") as send:
                self.assertEqual(lights.operate(-1,["resume","50"]),state)
                send.assert_not_called()
        dark = bytes([136,2,51,0,0,0,0,0])
        restored = bytes([136,2,51,0,50,0,0,0])
        with patch.object(lights.Path,"read_text",return_value="1"), patch.object(
                lights,"effect",side_effect=[dark,restored]),patch.object(lights,"feature") as send,patch.object(lights.time,"sleep"):
            self.assertEqual(lights.operate(-1,["resume","50"]),restored)
            send.assert_called_once_with(-1,9,2,50)

    def test_battery_resume_rechecks_power_and_level_under_lock(self):
        for ac, state in [("1", IDLE), ("", IDLE), ("0", STATIC), ("?", IDLE)]:
            with patch.object(lights.Path, "read_text", return_value=ac), patch.object(
                    lights, "effect", return_value=state), patch.object(lights, "feature") as send:
                self.assertEqual(lights.operate(-1, ["resume-battery", "36"]), state)
                send.assert_not_called()
        for level in range(1, 51):
            expected = IDLE[:4] + bytes([level]) + IDLE[5:]
            with patch.object(lights.Path, "read_text", return_value="0"), patch.object(
                    lights, "effect", side_effect=[IDLE, expected]), patch.object(
                    lights, "feature") as send, patch.object(lights.time, "sleep"):
                self.assertEqual(lights.operate(-1, ["resume-battery", str(level)]), expected)
                send.assert_called_once_with(-1, 9, 2, level)

    def test_resume_never_repeats_a_lost_reply(self):
        with patch.object(lights.Path,"read_text",return_value="1"), patch.object(
                lights,"effect",side_effect=[IDLE,OSError("lost")]),patch.object(lights,"feature") as send,patch.object(lights.time,"sleep"):
            with self.assertRaises(OSError):
                lights.operate(-1,["resume","50"])
            send.assert_called_once_with(-1,9,2,50)

    def test_idle_response(self):
        with patch.object(lights, "effect", return_value=IDLE):
            self.assertEqual(lights.operate(-1, ["read"]), IDLE)

    def test_no_unknown_commands(self):
        for state in (b"", bytes(8), bytes([136, 2, 51, 0, 65, 0, 0, 0])):
            with self.assertRaises(OSError):
                lights.validate(state)

    def test_row_encoding(self):
        row = lights.rgb_row([10, 20, 30])
        self.assertEqual(len(row), 65)
        self.assertEqual(row, bytes([0] + [30] * 21 + [20] * 21 + [10] * 21 + [0]))

    def test_only_volatile_color(self):
        with (
            patch.object(lights, "effect", side_effect=[IDLE, STATIC]),
            patch.object(lights, "feature") as feature,
            patch.object(lights.os, "write", return_value=65) as send,
        ):
            self.assertEqual(
                lights.operate(-1, ["rgb", "0", "30", "255", "19"]), STATIC
            )
            self.assertEqual(
                feature.call_args_list,
                [call(-1, 8, 2, 51, 0, 19, 0, 0, 0)]
                + [call(-1, 22, 0, i) for i in range(6)],
            )
            self.assertEqual(send.call_count, 6)

    def test_partial_write_fails(self):
        with (
            patch.object(lights, "feature"),
            patch.object(lights.os, "write", return_value=32),
            self.assertRaises(OSError),
        ):
            lights.static_color(-1, [8, 40, 120], 20)

    def test_interruption_at_each_rgb_row_stops_the_transfer(self):
        for row in range(6):
            with (
                self.subTest(row=row),
                patch.object(lights, "effect", return_value=STATIC) as read,
                patch.object(lights, "feature") as feature,
                patch.object(lights.os, "write", side_effect=[65] * row + [32]) as write,
                self.assertRaises(OSError),
            ):
                lights.operate(-1, ["rgb","12","34","56","19"])
            self.assertEqual(write.call_count,row+1)
            self.assertEqual(read.call_count,1)
            self.assertEqual(feature.call_args_list[-1],call(-1,22,0,row))

    def test_short_or_wrong_controller_report_cannot_trigger_a_write(self):
        for report in [STATIC[:n] for n in range(8)] + [
            bytes([0,2,51,0,9,0,0,0]),
            bytes([136,4,51,0,9,0,0,0]),
            bytes([136,2,51,0,51,0,0,0]),
        ]:
            with (
                self.subTest(report=report),
                patch.object(lights,"effect",return_value=report),
                patch.object(lights,"feature") as send,
                self.assertRaises(OSError),
            ):
                lights.operate(-1,["level","36"])
            send.assert_not_called()

    def test_invalid_args_never_write(self):
        with (
            patch.object(lights, "effect", return_value=IDLE),
            patch.object(lights, "feature") as feature,
        ):
            for args in [
                ["level", "51"],
                ["level", "0"],
                ["rgb", "256", "50", "1", "12"],
                ["other"],
                ["rgb", "1", "0", "0", "0"],
            ]:
                with self.assertRaises(ValueError):
                    lights.operate(-1, args)
            feature.assert_not_called()

    def test_off_preserves_effect(self):
        on = bytes((136, 3, 5, 5, 10, 8, 1, 0))
        with (
            patch.object(lights, "effect", side_effect=[on, IDLE, IDLE, on]),
            patch.object(lights, "feature") as feature,
        ):
            self.assertEqual(lights.operate(-1, ["off"]), IDLE)
            self.assertEqual(lights.operate(-1, ["level", "10"]), on)
            self.assertEqual(
                feature.call_args_list, [call(-1, 9, 2, 0), call(-1, 9, 2, 10)]
            )

    def test_stopped_controller_rejects_level(self):
        with (
            patch.object(
                lights, "effect", return_value=bytes((136, 1, 5, 5, 0, 8, 1, 0))
            ),
            patch.object(lights, "feature") as feature,
            self.assertRaises(OSError),
        ):
            lights.operate(-1, ["level", "10"])
        feature.assert_not_called()

    def test_failed_level_readback(self):
        with (
            patch.object(lights, "effect", return_value=STATIC),
            patch.object(lights, "feature"),
            self.assertRaises(OSError),
        ):
            lights.operate(-1, ["level", "23"])


if __name__ == "__main__":
    unittest.main()
