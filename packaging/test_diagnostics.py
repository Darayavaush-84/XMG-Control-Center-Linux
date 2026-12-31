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

    def test_guided_observation(self):
        monitor = self.enterContext(patch.object(d, "Monitor")).return_value
        monitor.status = "listening"
        monitor.poll.return_value = []
        self.enterContext(patch.object(d.select, "select", return_value=([1], [], [])))
        self.enterContext(patch.object(d.time, "sleep"))
        self.enterContext(patch.object(d.sys, "stdin", io.StringIO("private-value\n")))
        self.enterContext(patch("builtins.input", side_effect=["s", "r", "y", "n", "q"]))
        self.enterContext(patch.object(d, "sample", side_effect=[{"acpi": "balanced"}] + [{"acpi": "performance"}] * 6))
        data = {"tests": []}
        session = d.EventSession()
        try:
            d.guided(data, session)
        finally:
            session.finish()
        self.assertEqual(data["tests"][1]["changed"], ["acpi"])
        self.assertEqual(data["tests"][1]["user_observation"], "y")
        self.assertNotIn("private-value", json.dumps(data))
        monitor.close.assert_called_once()

    def test_skipping_and_interruption(self):
        monitor = self.enterContext(patch.object(d, "Monitor")).return_value
        self.enterContext(patch("builtins.input", side_effect=["s", "r"]))
        self.enterContext(patch.object(d, "observe", side_effect=KeyboardInterrupt))
        data = {"tests": []}
        monitor.poll.return_value = []
        session = d.EventSession()
        with self.assertRaises(KeyboardInterrupt):
            try:
                d.guided(data, session)
            finally:
                session.finish()
        self.assertEqual(data["tests"], [{"test": "idle", "status": "skipped"}])
        monitor.close.assert_called_once()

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

    def test_table_hash_allowlist(self):
        self.command.side_effect = None
        self.command.return_value.stdout = "a" * 64 + "  " + str(d.SYS / "firmware/acpi/tables/SSDT2") + "\n"
        data = {"SSDT2": {"sha256": None}, "MSDM": {"sha256": None}, "../junk": {"sha256": None}}
        d.table_hashes(data)
        self.assertEqual(data["SSDT2"]["sha256"], "a" * 64)
        self.assertEqual(self.command.call_args.args[0], ["/usr/bin/sudo", "/usr/bin/sha256sum", "--",
                                                       d.SYS / "firmware/acpi/tables/SSDT2"])

    def test_acpi_phases_and_archive(self):
        monitor = self.enterContext(patch.object(d, "Monitor")).return_value
        monitor.sock = None  # deterministic drains at phase boundaries
        monitor.status = "listening"
        note = {"class": "wmi", "bus": "PNP0C14:04", "notification": "D2"}
        monitor.poll.side_effect = [[note], [note], [note], [note, note], [note], [note]]
        self.enterContext(patch.object(d.select, "select", return_value=([1], [], [])))
        self.enterContext(patch.object(d.time, "sleep"))
        self.enterContext(patch.object(d.sys, "stdin", io.StringIO("\n")))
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
            self.assertEqual(json.loads(z.read("acpi-events.json")), log)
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
