"""Offline diagnostic fixtures, synthetic ACPI messages and report privacy checks."""
import contextlib
import hashlib
import importlib.util
import io
import json
from pathlib import Path
import struct
import tempfile
import unittest
from unittest.mock import patch
import zipfile

ROOT = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location("diagnose", ROOT / "diagnose.py")
d = importlib.util.module_from_spec(spec)
spec.loader.exec_module(d)


class DiagnosticTests(unittest.TestCase):
    def setUp(self):
        self.base = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.enterContext(patch.object(d, "SYS", self.base / "sys"))
        self.enterContext(contextlib.redirect_stdout(io.StringIO()))
        self.command = self.enterContext(patch.object(d.subprocess, "run"))
        self.command.side_effect = AssertionError("Unexpected external command")

    def put(self, path, text):
        p = d.SYS / path
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(text)

    def test_inventory_privacy(self):
        self.put("class/dmi/id/product_name", "XMG NEO (M21)")
        self.put("class/dmi/id/board_name", "GMxTGxx")
        for field in ("product_uuid", "chassis_asset_tag", "board_serial", "product_serial", "product_sku"):
            self.put("class/dmi/id/" + field, "private-value")
        self.put("class/dmi/id/bios_vendor", "/home/private-value")
        self.put("class/dmi/id/sys_vendor", "private-value@example.org")
        self.put("class/dmi/id/bios_version", "00:11:22:33:44:55")
        self.put("class/net/wlan0/address", "private-value")
        self.put("class/power_supply/BAT0/type", "Battery")
        self.put("class/power_supply/BAT0/serial_number", "private-value")
        self.put("class/power_supply/BAT0/charge_control_end_threshold", "80")
        self.put("firmware/acpi/tables/DSDT", "private-value")
        self.put("firmware/acpi/tables/MSDM", "private-value")
        self.put("bus/usb/devices/1-2/idVendor", "048d")
        self.put("bus/usb/devices/1-2/serial", "private-value")
        self.put("bus/usb/devices/1-2/product", "private-value")
        self.put("bus/usb/devices/1-3/idVendor", "beef")
        self.put("bus/wmi/devices/" + d.E20 + "-2/instance_count", "10")
        self.put("bus/wmi/devices/" + d.E20 + "-2/xmg_status", "private-value")
        self.put("class/hwmon/hwmon1/name", "private-value")
        self.put("class/hwmon/hwmon1/fan1_input", "private-value")
        data = d.inventory()
        self.assertEqual(data["wmi"][0]["instance_count"], "10")
        self.assertEqual(len(data["devices"]["internal_usb_or_ite"]), 1)
        self.assertEqual(data["baseline"]["supply0.charge_control_end_threshold"], "80")
        self.assertEqual(list(data["acpi_tables"]), ["DSDT"])
        self.assertEqual(data["acpi_tables"]["DSDT"]["sha256"], hashlib.sha256(b"private-value").hexdigest())
        archive = d.save(data, self.base, {"events": []})
        self.assertEqual(archive.parent.stat().st_mode & 0o077, 0)
        with zipfile.ZipFile(archive) as z:
            self.assertEqual(set(z.namelist()), {"report.json", "summary.txt", "acpi-events.json"})
            for name in z.namelist():
                text = z.read(name).decode()
                self.assertEqual(text, (archive.parent / name).read_text())
                self.assertNotIn("private-value", text)
                self.assertNotIn("00:11:22", text)
                self.assertNotIn(str(self.base), text)
                if name != "acpi-events.json":
                    self.assertIn("GMxTGxx", text)
                self.assertEqual(z.getinfo(name).date_time[0], 1980)

    def test_sparse_unknown_hardware(self):
        report = d.inventory()
        self.assertEqual(report["baseline"], {})
        self.assertEqual(report["wmi"], [])
        self.assertIn("unavailable", d.summary(report))
        self.assertFalse(self.command.called)

    def test_profile_and_thermal_fields(self):
        for path, value in (("class/hwmon/hwmon0/name", "coretemp"),
                            ("class/hwmon/hwmon0/temp1_input", "65000"),
                            ("class/hwmon/hwmon0/temp1_crit", "99000"),
                            ("class/powercap/intel-rapl:0/constraint_0_power_limit_uw", "35000000"),
                            ("class/leds/vendor::kbd_backlight/brightness", "3"),
                            ("class/input/input1/name", "Uniwill WMI hotkeys"),
                            ("class/input/input1/capabilities/key", "100000000000000 0 0"),
                            ("firmware/acpi/platform_profile", "balanced")):
            self.put(path, value)
        data = d.inventory()
        self.assertEqual(data["hotkeys"], [{"uniwill_f14": True}])
        self.assertEqual(set(data["baseline"].values()), {"65000", "35000000", "3", "balanced"})

    def test_events(self):
        def message(device, bus, value=210):
            payload = d.ACPI_EVENT.pack(device, bus, value, 0xDEADBEEF)
            return struct.pack("=IH10xB3xHH", 24 + len(payload), 32, 1, 4 + len(payload), 1) + payload
        msg = message(b"wmi", b"PNP0C14:04")
        self.assertEqual(list(d.events(msg, 32)), [{"class": "wmi", "bus": "PNP0C14:04", "notification": "D2"}])
        self.assertEqual(list(d.events(msg, 31)), [])
        self.assertEqual(list(d.events(msg[:-1], 32)), [])
        for ignored in (b"keyboard", b"input", b"hid", b"kbd", b"key", b"input0", b"mouse"):
            self.assertEqual(list(d.events(message(ignored, b"private"), 32)), [])
        for kind in (b"button/lid", b"button/power", b"button/sleep", b"hotkey"):
            self.assertEqual(list(d.events(message(kind, b"private"), 32)),
                             [{"class": kind.decode(), "notification": "D2"}])
        for kind, label in ((b"vendor-private", "unknown"), (b"button/private", "button/other")):
            self.assertEqual(list(d.events(message(kind, b"private"), 32)),
                             [{"class": label, "notification": "D2"}])
        self.assertFalse(list(d.events(message(b"private", b"secret", 0xDEADBEEF), 32)))
        self.assertEqual(list(d.events(message(b"wmi", b"private"), 32)), [{"class": "wmi", "notification": "D2"}])

    def offline_session(self):
        monitor = self.enterContext(patch.object(d, "Monitor")).return_value
        monitor.sock = None
        monitor.status = "unavailable"
        monitor.poll.return_value = []
        self.enterContext(patch.object(d.time, "sleep"))
        session = d.EventSession()
        self.addCleanup(session.finish)
        return session

    def test_idle_ends_automatically(self):
        session = self.offline_session()
        clock = [0.0]
        def wait(seconds):
            clock[0] += seconds
        with patch.object(d.time, "monotonic", side_effect=lambda: clock[0]), \
                patch.object(d, "step_input", side_effect=wait), patch("builtins.input", side_effect=AssertionError):
            row = d.observe(session, "Wait", "idle", 1)
        self.assertEqual(row["acknowledged_ms"], 5000)
        self.assertEqual(row["outcome"], "completed")
        self.assertNotIn("user_observation", row)

    def test_profile_requires_stable_readings(self):
        session = self.offline_session()
        key = "e20.xmg_status"
        before = {key: "balanced auto rw", "acpi.platform_profile": "performance"}
        after = {key: "enthusiast auto rw"}
        readings = [before] + [after] * 10
        with patch.object(d, "sample", side_effect=readings), \
                patch.object(d, "step_input", side_effect=[None] * 4 + [""]) as wait, \
                patch("builtins.input", side_effect=AssertionError):
            row = d.observe(session, "Press once", "profile", 1)
        self.assertEqual(wait.call_count, 5)
        self.assertEqual(row["profile"], {"source": key, "before": "Balanced", "after": "Enthusiast"})
        self.assertNotIn("user_observation", row)
        self.assertIn("Profile changed from Balanced to Enthusiast", d.sys.stdout.getvalue())
        self.assertNotIn("Did the performance mode change?", d.sys.stdout.getvalue())

    def test_transient_profile_requires_visual_answer(self):
        session = self.offline_session()
        before = {"acpi.platform_profile": "balanced"}
        after = {"acpi.platform_profile": "performance"}
        with patch.object(d, "sample", side_effect=[before] + [after] * 7 + [before]), \
                patch.object(d, "step_input", side_effect=[None, None, ""]), patch("builtins.input", return_value="3"):
            row = d.observe(session, "Press once", "profile", 1)
        self.assertEqual(row["outcome"], "inconclusive")
        self.assertIn("did not stay stable", d.sys.stdout.getvalue())
        self.assertNotIn("Profile changed", d.sys.stdout.getvalue())

    def test_unrelated_changes_trigger_visual_fallback(self):
        session = self.offline_session()
        clock = [0.0]
        def wait(seconds):
            clock[0] += seconds
            self.assertNotIn("Did the performance mode change?", d.sys.stdout.getvalue())
            if clock[0] >= 200:
                return ""
        def sample(paths):
            return {"platform-profile-0.profile": "balanced", "fan": str(clock[0])}
        with patch.object(d.time, "monotonic", side_effect=lambda: clock[0]), \
                patch.object(d, "step_input", side_effect=wait), patch.object(d, "sample", side_effect=sample), \
                patch("builtins.input", side_effect=["3"]), patch.object(d, "countdown", side_effect=AssertionError):
            row = d.observe(session, "Press once", "profile", 1)
        self.assertEqual(row["acknowledged_ms"], 200000)
        self.assertEqual(row["user_observation"], "unsure")
        self.assertEqual(row["outcome"], "inconclusive")
        self.assertIn("Do not press the button again", d.sys.stdout.getvalue())

    def test_enter_immediately_after_press_allows_delayed_profile_update(self):
        session = self.offline_session()
        key = "e20.xmg_status"
        self.put("status", "balanced auto rw")
        path = d.SYS / "status"
        def update(seconds):
            path.write_text("overboost auto rw")
        with patch.object(d, "sensors", return_value=({key: path}, {})), \
                patch.object(d, "step_input", side_effect=[""]), patch.object(d.time, "sleep", side_effect=update), \
                patch("builtins.input", side_effect=AssertionError):
            row = d.observe(session, "Press once", "profile", 1)
        self.assertEqual(row["profile"]["after"], "Overboost")
        self.assertNotIn("user_observation", row)

    def test_manual_actions_wait_without_a_deadline_and_bound_the_timeline(self):
        session = self.offline_session()
        for name in ("keyboard_down", "display", "resume"):
            clock = [0.0]
            def wait(seconds):
                clock[0] += seconds
                if clock[0] >= 300:
                    return "1"
            with patch.object(d.time, "monotonic", side_effect=lambda: clock[0]), \
                    patch.object(d, "step_input", side_effect=wait), patch.object(d, "TIMELINE_LIMIT", 4), \
                    patch.object(d, "sample", side_effect=lambda paths: {"fan": str(clock[0])}), \
                    patch.object(d, "countdown", side_effect=AssertionError):
                row = d.observe(session, "Action", name, 1)
            self.assertEqual(row["acknowledged_ms"], 300000)
            self.assertEqual(row["user_observation"], "y")
            self.assertTrue(row["timeline_truncated"])
            self.assertEqual(len(row["timeline"]), 4)
            self.assertEqual(row["before"]["fan"], "0.0")
            self.assertEqual(row["timeline"][-1]["changes"]["fan"], "300.0")

    def test_profile_skip_and_quit_before_confirmation(self):
        session = self.offline_session()
        for reply, status in (("s", "discarded"), ("q", "quit")):
            with patch.object(d, "step_input", side_effect=[None, reply]), \
                    patch("builtins.input", side_effect=AssertionError):
                self.assertEqual(d.observe(session, "Press once", "profile", 1), {"status": status})
        self.assertNotIn("Did the performance mode change?", d.sys.stdout.getvalue())

    def test_cycle_stops_when_starting_profile_returns(self):
        session = self.offline_session()
        start = {"acpi.platform_profile": "balanced"}
        next_mode = {"acpi.platform_profile": "performance"}
        steps = [{"status": "discarded"},
                 {"status": "completed", "before": start, "after": next_mode, "outcome": "completed"},
                 {"status": "completed", "before": next_mode, "after": start, "outcome": "completed"},
                 {"status": "quit"}]
        data = {"tests": []}
        with patch("builtins.input", side_effect=["1"]), patch.object(d, "observe", side_effect=steps) as run, \
                patch.object(d, "sample", return_value=start):
            d.guided(data, session)
        self.assertEqual([call.args[2] for call in run.call_args_list], ["idle", "profile", "profile", "keyboard_down"])
        self.assertEqual(data["restoration"]["profile"]["status"], "restored")
        self.assertEqual(len(d.outcomes(data)["completed"]), 2)

    def test_guided_observation(self):
        session = self.offline_session()
        data = {"tests": []}
        with patch.object(d, "step_input", side_effect=["s", "private-value", "", "", "q"]), \
                patch("builtins.input", side_effect=["1", "1", "4"]):
            d.guided(data, session)
        self.assertEqual(data["tests"][1]["user_observation"], "y")
        self.assertTrue(data["tests"][2]["reported_return"])
        self.assertNotIn("private-value", json.dumps(data))
        self.assertIn("[2/11] Performance profiles", d.sys.stdout.getvalue())
        self.assertNotIn("ACPI notifications", d.sys.stdout.getvalue())
        self.assertNotIn("changed readings", d.sys.stdout.getvalue())

    def test_check_restoration_only_compares_same_source(self):
        data = {}
        original = {"display": ("display0.brightness", "50"), "profile": ("e20.xmg_status", "Balanced")}
        with patch.object(d, "sample", return_value={"display0.brightness": "40", "acpi.platform_profile": "balanced"}):
            d.check_restoration(data, original)
        self.assertEqual(data["restoration"]["display"]["status"], "different")
        self.assertEqual(data["restoration"]["profile"]["status"], "unverified")
        self.assertIn("Restore your original screen brightness", d.sys.stdout.getvalue())

    def test_skipping_and_interruption(self):
        session = self.offline_session()
        data = {"tests": []}
        with patch("builtins.input", side_effect=["1"]), \
                patch.object(d, "observe", side_effect=[{"status": "discarded"}, KeyboardInterrupt]), \
                self.assertRaises(KeyboardInterrupt):
            d.guided(data, session)
        self.assertEqual(data["tests"], [{"test": "idle", "attempt": 1, "status": "skipped"}])
        self.assertEqual(data["restoration"]["profile"]["status"], "unverified")

    def test_inventory_only_no_browser_or_privileges(self):
        self.enterContext(patch.object(d.os, "geteuid", return_value=1000))
        self.enterContext(patch.object(d.sys, "argv", ["diagnose.py", "--inventory-only", "--output", str(self.base)]))
        self.enterContext(patch("builtins.input", side_effect=AssertionError))
        with patch.object(d.subprocess, "check_output", side_effect=FileNotFoundError):
            d.main()
        [archive] = self.base.glob("*/xmg-report.zip")
        self.assertFalse(self.command.called)
        with zipfile.ZipFile(archive) as z:
            self.assertEqual(json.loads(z.read("acpi-events.json"))["status"], "unavailable")

    def test_table_read_allowlist(self):
        data = {"SSDT2": {"size": 80}, "MSDM": {"size": 80}, "../junk": {"size": 80}}
        with patch.object(d.subprocess, "check_output", return_value=b"x"*80) as get:
            d.inspect_tables(data, True)
        self.assertEqual(data["SSDT2"]["sha256"], hashlib.sha256(b"x"*80).hexdigest())
        self.assertEqual(data["SSDT2"]["status"], "invalid header or checksum")
        get.assert_called_once_with(["/usr/bin/sudo", "/usr/bin/head", "-c", "4194305", "--",
                                     str(d.SYS / "firmware/acpi/tables/SSDT2")], timeout=90)

    def test_acpi_phases_and_archive(self):
        monitor = self.enterContext(patch.object(d, "Monitor")).return_value
        monitor.sock = None  # deterministic drains at phase boundaries
        monitor.status = "listening"
        note = {"class": "wmi", "bus": "PNP0C14:04", "notification": "D2"}
        monitor.poll.side_effect = [[note], [note], [note], [note, note], [note], [note]]
        self.enterContext(patch.object(d.select, "select", return_value=([1], [], [])))
        self.enterContext(patch.object(d.time, "sleep"))
        self.enterContext(patch.object(d.sys, "stdin", io.StringIO("\n1\n")))
        data = d.inventory()
        session = d.EventSession()
        session.mark("prompt")
        row = d.observe(session, "Action", "profile", 2)
        row.update(test="profile", attempt=2)
        data["tests"].append(row)
        log = session.finish()
        data["event_monitor"] = log["status"]
        self.assertEqual([x["phase"] for x in log["events"]],
                         ["inventory", "prompt", "before", "action", "action", "after", "prompt"])
        self.assertEqual(row["acpi"]["by_notification"]["wmi PNP0C14:04 D2"], {"before": 1, "action": 2, "after": 1})
        self.assertEqual(sum(len(x["events"]) for x in row["timeline"]), 3)
        self.assertEqual(log["events"][3]["attempt"], 2)
        with zipfile.ZipFile(d.save(data, self.base, log)) as z:
            self.assertEqual(json.loads(z.read("acpi-events.json")), log | {"diagnostic_version": d.VERSION, "mode": "basic"})
            self.assertIn(b"wmi PNP0C14:04 D2: 1 / 2 / 1", z.read("summary.txt"))

    def test_continuous_acpi_while_waiting(self):
        monitor = self.enterContext(patch.object(d, "Monitor")).return_value
        ready = d.threading.Event()
        def poll():
            if d.threading.current_thread() is not d.threading.main_thread() and not ready.is_set():
                ready.set()
                return [{"class": "button/lid", "notification": "80"}]
            return []
        monitor.poll.side_effect = poll
        session = d.EventSession()
        try:
            session.mark("prompt")
            self.assertTrue(ready.wait(2))
        finally:
            log = session.finish()
        self.assertFalse(session.worker.is_alive())
        self.assertEqual(log["events"][0]["class"], "button/lid")
        self.assertEqual(log["events"][0]["phase"], "prompt")

    def test_acpi_bound_and_discard(self):
        monitor = self.enterContext(patch.object(d, "Monitor")).return_value
        monitor.sock = None
        note = {"class": "battery", "notification": "80"}
        monitor.poll.side_effect = [[note], [note] * 5, []]
        session = d.EventSession()
        session.LIMIT = 3
        first = session.mark("action", "ac", 1)[0]
        session.mark("prompt")
        self.assertEqual(len(session.records), 3)
        session.discard(first)
        log = session.finish()
        self.assertEqual(log["dropped"], 3)
        self.assertEqual(len(log["events"]), 1)
        self.assertEqual(log["events"][0]["phase"], "inventory")

    def test_choice_and_report_version(self):
        for choice, mode in (("1", "basic"), ("2", "advanced"), ("", "advanced"), ("3", "extended")):
            with patch("builtins.input", return_value=choice):
                self.assertEqual(d.mode_menu(), mode)
            data = d.inventory(mode)
            with zipfile.ZipFile(d.save(data, self.base, {"events": []})) as z:
                self.assertIn(d.VERSION.encode(), z.comment)
                self.assertIn(mode.title(), z.read("summary.txt").decode())
                self.assertIn(f"Diagnostic Tool {d.VERSION}".encode(), z.read("summary.txt"))
                for item in ("report.json", "acpi-events.json"):
                    obj = json.loads(z.read(item))
                    self.assertEqual(obj["diagnostic_version"], d.VERSION)
                    self.assertEqual(obj["mode"], mode)

    def test_exit_does_not_collect_or_save(self):
        with patch("builtins.input", return_value="0"), patch.object(d, "EventSession") as session, \
                patch.object(d.sys, "argv", ["diagnose.py"]), patch.object(d.os, "geteuid", return_value=1000):
            d.main()
        session.assert_not_called()
        self.command.assert_not_called()

    def test_hid_structure(self):
        raw = bytes.fromhex("85 04 75 08 95 40 81 02 91 02 a4 95 08 b1 02 b4")
        items = d.hid_layout(raw)
        self.assertEqual([(i["type"], i["wire_bytes"]) for i in items],
                         [("feature", 9), ("input", 65), ("output", 65)])
        for bad in (b"", b"\x75", b"\xb4", b"\xfe\xff", b"\x85\x00", b"\x81\x01"):
            self.assertIsNone(d.hid_layout(bad))

    def test_aml_filters_unknown_names_and_bytes(self):
        raw = bytearray(b"DSDT" + bytes(32) + b"\x14\x06WMBC\x03\x14\x06ABCD\x02private-value")
        raw[4:8] = len(raw).to_bytes(4, "little")
        raw[9] = (-sum(raw)) % 256
        info = d.acpi_structure(bytes(raw), "DSDT")
        self.assertEqual(info["method_candidates"], [{"name": "WMBC", "arguments": 3}])
        self.assertNotIn("private", json.dumps(info))
        self.assertNotEqual(d.acpi_structure(bytes(raw), "SSDT")["status"], "scanned")

    def test_power_and_frequency(self):
        old = {"intel-rapl:0.energy_uj": "95000000"}
        new = {"intel-rapl:0.energy_uj": "5000000", "intel-rapl:0.max_energy_range_uj": "100000000",
               "policy0.frequency_khz": "2200000", "hwmon0.coretemp.temp1_input": "56250"}
        values = d.metrics(new, old, 2)
        self.assertEqual(values["intel-rapl:0.mean_watts"], 5)
        self.assertEqual(values["cpu.mean_policy_mhz"], 2200)
        self.assertEqual(values["hwmon0.coretemp.temp1_input_c"], 56.25)
        self.assertNotIn("intel-rapl:0.energy_uj", values)

    def test_extended_window_can_end_early(self):
        monitor = self.enterContext(patch.object(d, "Monitor")).return_value
        monitor.sock = None
        monitor.poll.return_value = []
        session = d.EventSession()
        with patch.object(d, "sample", return_value={"hwmon1.xmge20.fan1_input": "1700"}), \
                patch.object(d.select, "select", return_value=([1], [], [])), \
                patch.object(d.sys, "stdin", io.StringIO("\n")):
            result = d.long_observation(session, "profile", 1, 120)
        session.finish()
        self.assertEqual(len(result["samples"]), 1)
        self.assertEqual(result["ranges"]["hwmon1.xmge20.fan1_input_rpm"]["min"], 1700)

    def test_quit_during_monitoring_saves_available_samples(self):
        session = self.offline_session()
        result = {}
        with patch("builtins.input", return_value="2"), patch.object(d, "step_input", return_value="q"):
            self.assertEqual(d.monitor_window(session, "idle", 1, result), "q")
        self.assertEqual(len(result["monitoring"]["samples"]), 1)

    def test_no_brightness_change_skips_reverse_shortcut(self):
        session = self.offline_session()
        data = {"tests": []}
        with patch("builtins.input", side_effect=["2"]), patch.object(d, "step_input", side_effect=["s", "2", "q"]):
            d.guided(data, session)
        self.assertEqual(data["tests"][2]["outcome"], "inconclusive")
        self.assertEqual(data["tests"][3], {"test": "keyboard_up", "status": "skipped"})
        self.assertNotIn("Raise the keyboard brightness", d.sys.stdout.getvalue())

    def test_advanced_skips_suspend_extended_offers_it(self):
        for mode in ("advanced", "extended"):
            data = d.inventory(mode)
            with patch("builtins.input", return_value="s"), patch.object(d, "step_input", return_value="s"), \
                    patch.object(d, "Monitor") as mock:
                mock.return_value.sock = None
                mock.return_value.poll.return_value = []
                session = d.EventSession()
                d.guided(data, session)
                session.finish()
            self.assertEqual("resume" in [s["test"] for s in data["tests"]], mode == "extended")

    def test_privacy_gate_rejects_leaks_before_writing(self):
        with self.assertRaises(ValueError):
            d.save(d.inventory(), self.base, {"events": [{"class": "person@example.org"}]})
        self.assertFalse(list(self.base.glob("xmg-report-*")))

    def test_view_and_exit_never_open_browser(self):
        data = d.inventory()
        with patch("builtins.input", side_effect=["1", "2", "n", "3"]):
            d.report_menu(data)
        self.command.assert_not_called()
