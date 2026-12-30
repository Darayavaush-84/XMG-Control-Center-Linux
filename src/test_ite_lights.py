"""Prove del protocollo in memoria, senza dispositivi reali."""

import unittest
from unittest.mock import call, patch

import ite_lights as lights

IDLE = bytes((136, 3, 5, 5, 0, 8, 1, 0))
STATIC = bytes((136, 2, 51, 0, 19, 0, 0, 0))
RAINBOW = bytes.fromhex("88 00 05 05 24 08 01 00")


class KeyboardTest(unittest.TestCase):
    def test_initial_rainbow_is_already_lit(self):
        with patch.object(lights, "effect", return_value=RAINBOW), patch.object(
            lights, "feature"
        ) as send:
            for args in (["read"], ["resume", "50"], ["resume-battery", "50"]):
                self.assertEqual(lights.operate(-1, args), RAINBOW)
            send.assert_not_called()

    def test_only_observed_zero_control_signature_is_admitted(self):
        with patch.object(lights, "effect") as read, patch.object(lights, "feature") as send:
            for i, current in enumerate(RAINBOW):
                for value in range(256):
                    if value == current:
                        continue
                    report = RAINBOW[:i] + bytes([value]) + RAINBOW[i+1:]
                    read.return_value = report
                    if i == 1 and value in (1, 2, 3):
                        self.assertEqual(lights.operate(-1, ["read"]), report)
                    else:
                        with self.assertRaises(OSError):
                            lights.operate(-1, ["level", "36"])
            send.assert_not_called()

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
