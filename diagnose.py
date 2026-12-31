#!/usr/bin/env python3
"""Local XMG inventory and guided observations. No device writes or automatic uploads."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import select
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import time
import zipfile

SYS = Path("/sys")
ISSUE = "https://github.com/Darayavaush-84/XMG-Control-Center-Linux/issues/new?title=%5BHardware%20support%5D%20&body=I%20would%20like%20to%20request%20support%20for%20this%20model.%20I%20have%20reviewed%20the%20attached%20diagnostic%20report."
GUID = r"[0-9A-Fa-f]{8}(?:-[0-9A-Fa-f]{4}){3}-[0-9A-Fa-f]{12}"
ACPI_EVENT = struct.Struct("=20s15sxII")
E20 = "ABBC0F6F-8EA1-11D1-00A0-C90629100000"
DMI = "sys_vendor product_name board_vendor board_name bios_vendor bios_version bios_date ec_firmware_release"
MODULES = ("xmg_e20", "uniwill_wmi", "tuxedo_keyboard", "tuxedo_io", "tuxedo_drivers",
           "ite_8291", "hid_generic", "intel_pstate", "intel_rapl_msr", "amd_pstate",
           "nvidia", "nouveau", "amdgpu", "i915", "xe", "wmi", "acpi_call", "ec_sys")


def read(path, pattern=r"[a-zA-Z0-9 _.,()+:/-]{1,96}"):
    try:
        with path.open("rb") as f:
            value = f.read(512).decode("ascii").strip()
        if re.search(GUID + r"|(?:[0-9a-fA-F]{2}[:-]){5}[0-9a-fA-F]{2}|/home/|/Users/|\b(?:serial|asset tag|uuid)\b", value, re.I):
            return None
        if re.fullmatch(pattern, value):
            return value
    except (OSError, UnicodeError):
        pass
    return None


def fields(node, names):
    return {name: read(node / name) for name in names.split()}


def driver(node):
    link = node / "driver"
    if link.is_symlink():
        name = link.readlink().name
        if re.fullmatch(r"[a-zA-Z0-9_.-]{1,48}", name):
            return name
    return None


def nodes(path, pattern):
    return sorted(p for p in path.glob("*") if re.fullmatch(pattern, p.name))


def cpu_model():
    try:
        with open("/proc/cpuinfo", encoding="ascii", errors="ignore") as f:
            for line in f:
                if line.startswith("model name"):
                    value = " ".join(line.partition(":")[2].split())
                    if re.fullmatch(r"[A-Za-z0-9() .+@/-]{1,128}", value):
                        return value
                    break
    except OSError:
        pass
    return None


def kernel():
    release = os.uname().release
    match = re.match(r"[0-9]+(?:\.[0-9]+){1,2}", release)
    family = next((name for name in ("cachyos-lts", "cachyos", "lts", "zen", "hardened", "generic")
                   if "-" + name in release), "other")
    return {"version": match[0] if match else None, "family": family, "arch": os.uname().machine}


def platform_details():
    cpu = SYS / "devices/system/cpu"
    memory = None
    try:
        with open("/proc/meminfo", encoding="ascii") as f:
            match = re.fullmatch(r"MemTotal:\s+(\d+) kB\s*", f.readline())
            if match:
                memory = round(int(match[1]) / 1048576)
    except OSError:
        pass
    acpi = []
    for node in nodes(SYS / "bus/acpi/devices", r"(?:PNP0C(?:09|0A|14)|PNP0C0D|ACPI000[378CE]):[0-9a-fA-F]{2}"):
        acpi.append({"id": node.name, "namespace": read(node / "path", r"\\[A-Z0-9_.]{1,96}")})
    return {"logical_cpus": len(nodes(cpu, r"cpu\d+")), "memory_gib_rounded": memory,
            "acpi_devices": acpi, "efi": (SYS / "firmware/efi").is_dir()}


def digest(path):
    try:
        with path.open("rb") as f:
            data = f.read(4 * 1024 * 1024 + 1)
        if 0 < len(data) <= 4 * 1024 * 1024:
            return hashlib.sha256(data).hexdigest()
    except OSError:
        pass
    return None


def tables():
    result = {}
    for p in nodes(SYS / "firmware/acpi/tables", r"(?:DSDT|SSDT[0-9]*)"):
        try:
            result[p.name] = {"size": p.stat().st_size, "sha256": digest(p)}
        except OSError:
            continue
    return result


def table_hashes(data):
    # Only hash fixed kernel table names. Never run this script or an AML interpreter as root.
    missing = [SYS / "firmware/acpi/tables" / name for name, row in data.items()
               if not row["sha256"] and re.fullmatch(r"(?:DSDT|SSDT[0-9]*)", name)]
    if not missing:
        return
    try:
        out = subprocess.run(["/usr/bin/sudo", "/usr/bin/sha256sum", "--", *missing],
                             stdout=subprocess.PIPE, timeout=90, text=True)
    except (OSError, subprocess.SubprocessError):
        print("Table hashes unavailable. Continuing without them.")
        return
    for line in out.stdout.splitlines():
        value, _, path = line.partition("  ")
        if re.fullmatch("[a-f0-9]{64}", value) and Path(path) in missing:
            data[Path(path).name]["sha256"] = value


def wmi():
    interfaces = []
    for node in nodes(SYS / "bus/wmi/devices", GUID + r"(?:-\d+)?"):
        # GUIDs describe firmware interfaces, never the machine's DMI UUID.
        bus = next((s for s in node.resolve().parts if re.fullmatch(r"PNP0C14:[0-9A-Fa-f]{2}", s)), None)
        interfaces.append({"guid": node.name[:36], "bus": bus, "driver": driver(node),
                           **fields(node, "instance_count notify_id object_id expensive")})
    return interfaces


def devices():
    pci, keyboards, hid = [], [], []
    for p in nodes(SYS / "bus/pci/devices", r"[a-fA-F0-9:.]+"):
        kind = read(p / "class", "0x[0-9a-fA-F]{6}")
        if kind and kind[2:4] in ("03", "06", "0c", "11"):
            pci.append({"driver": driver(p), **fields(p, "class vendor device revision subsystem_vendor subsystem_device")})
    for p in nodes(SYS / "bus/usb/devices", r"\d+-[\d.]+"):
        # Limit the report to ITE lighting controllers and fixed internal HID devices.
        interfaces = [fields(i, "bInterfaceNumber bInterfaceSubClass bInterfaceProtocol")
                      for i in sorted(p.glob(p.name + ":*")) if read(i / "bInterfaceClass") == "03"]
        if read(p / "idVendor") == "048d" or (interfaces and read(p / "removable") == "fixed"):
            keyboards.append({**fields(p, "idVendor idProduct bcdDevice"), "interfaces": interfaces})
    for p in nodes(SYS / "bus/hid/devices", r"0003:048[Dd]:[0-9a-fA-F]{4}\.[0-9a-fA-F]+"):
        hid.append({"product": p.name[10:14], "driver": driver(p),
                    "descriptor_sha256": digest(p / "report_descriptor")})
    return {"pci_controllers": pci, "internal_usb_or_ite": keyboards, "ite_hid": hid}


def hotkeys():
    # Static capability bits only, never /dev/input or key events.
    found = []
    for node in nodes(SYS / "class/input", r"input\d+"):
        if read(node / "name") != "Uniwill WMI hotkeys":
            continue
        keys = read(node / "capabilities/key", r"[0-9a-fA-F ]{1,256}")
        # The bitmap is a sequence of 64-bit words with no leading zero padding.
        words = keys.split()[::-1] if keys else []
        found.append({"uniwill_f14": len(words) >= 3 and bool(int(words[2], 16) & (1 << 56)) if keys else None})
    return found


def sensors():
    """Enumerate only selected sysfs attributes. Paths never leave the process."""
    paths, details = {}, {}
    def add(prefix, node, names):
        for name in names.split():
            path = node / name
            if path.is_file():
                paths[prefix + "." + name] = path

    firmware = SYS / "firmware/acpi"
    add("acpi", firmware, "platform_profile")
    details["platform_choices"] = read(firmware / "platform_profile_choices")
    for p in nodes(SYS / "class/platform-profile", r"platform-profile-?\d+"):
        details[p.name] = fields(p, "name choices")
        add(p.name, p, "profile")
    for p in nodes(SYS / "class/hwmon", r"hwmon\d+"):
        name = read(p / "name")
        if not name or not re.fullmatch(r"(?:coretemp|k10temp|zenpower|acpitz|pch_\w+|xmge20|uniwill|tuxedo\w*|amdgpu|nouveau|nvidia|i915|xe|asus|dell_smm|thinkpad)", name):
            continue
        prefix = p.name + "." + name
        details[prefix] = {}
        for item in nodes(p, r"(?:temp|fan)\d+_input|pwm\d+(?:_enable)?|power\d+_(?:cap|average)"):
            paths[prefix + "." + item.name] = item
            if item.name.endswith("_input"):
                details[prefix][item.name] = read(p / item.name.replace("_input", "_label"))
    for i, p in enumerate(nodes(SYS / "class/power_supply", r".+")):
        kind = read(p / "type")
        if kind not in ("Mains", "Battery", "USB", "USB_C", "USB_PD"):
            continue
        prefix = f"supply{i}"
        details[prefix] = {"type": kind}
        if kind == "Battery":
            details[prefix].update(fields(p, "technology energy_full_design charge_full_design"))
            add(prefix, p, "status capacity charge_control_start_threshold charge_control_end_threshold charge_behaviour power_now current_now voltage_now")
        else:
            add(prefix, p, "online")
    for p in nodes(SYS / "class/powercap", r"(intel|amd)-rapl:\d+"):
        details[p.name] = {"domain": read(p / "name")}
        for limit in nodes(p, r"constraint_\d+_power_limit_uw"):
            stem = limit.name.split("power_limit")[0]
            details[p.name][stem + "name"] = read(p / (stem + "name"))
            add(p.name, p, limit.name + " " + stem + "time_window_us")
    cpu = SYS / "devices/system/cpu"
    for p in nodes(cpu / "cpufreq", r"policy\d+"):
        if read(p / "scaling_driver") not in details.get("cpu_drivers", []):
            details.setdefault("cpu_drivers", []).append(read(p / "scaling_driver"))
        add(p.name, p, "energy_performance_preference scaling_governor scaling_max_freq scaling_min_freq")
    add("cpu", cpu / "intel_pstate", "no_turbo max_perf_pct min_perf_pct")
    add("cpu", cpu / "cpufreq", "boost")
    for i, p in enumerate(nodes(SYS / "class/leds", r".*:kbd_backlight(?:_\d+)?")):
        add(f"keyboard{i}", p, "brightness max_brightness")
    for i, p in enumerate(nodes(SYS / "class/backlight", r".+")):
        add(f"display{i}", p, "actual_brightness brightness max_brightness")
    for p in nodes(SYS / "class/drm", r"card\d+"):
        details[p.name] = fields(p / "device", "vendor device")
        add(p.name, p / "device/power", "runtime_status")
        add(p.name, p / "device", "power_dpm_force_performance_level")
    for p in nodes(SYS / "bus/wmi/devices", E20 + r"(?:-\d+)?"):
        if driver(p) == "xmg-e20":
            add("e20", p, "xmg_status xmg_lightbar")
    return paths, details


def sample(paths):
    return {key: read(path) for key, path in paths.items()}


def fast_paths(paths):
    # Firmware-backed sensors can take hundreds of milliseconds per field. Poll them
    # only at the boundaries and periodically during long observations.
    return {k: v for k, v in paths.items() if not k.startswith(("hwmon", "e20.", "supply"))
            or k.endswith(".online")}


def inventory():
    paths, details = sensors()
    data = {"schema": 1, "kernel": kernel(), "dmi": fields(SYS / "class/dmi/id", DMI),
            "cpu": cpu_model(), "platform": platform_details(), "devices": devices(), "acpi_tables": tables(), "wmi": wmi(),
            "modules": {m: read(SYS / "module" / m / "version") or "loaded"
                        for m in MODULES if (SYS / "module" / m).is_dir()},
            "sleep_modes": read(SYS / "power/mem_sleep", r"[a-zA-Z0-9 \[\]]+"),
            "hotkeys": hotkeys(), "interfaces": details, "baseline": sample(paths),
            "event_monitor": "not requested", "tests": []}
    return data


ACPI_CLASSES = {
    b"wmi", b"battery", b"ac_adapter", b"video", b"thermal_zone", b"processor",
    b"button/lid", b"button/power", b"button/sleep", b"button/wlan", b"button/mute",
    b"button/volumeup", b"button/volumedown", b"button/prog1", b"button/prog2",
    b"hotkey", b"ibm/hotkey", b"button/hotkey", b"button", b"lid",
}


def events(raw, family):
    # Linux acpi_genl_event. Never persist data, arbitrary class names or device IDs.
    pos = 0
    while pos + 20 <= len(raw):
        size, kind = struct.unpack_from("=IH", raw, pos)
        if size < 20 or pos + size > len(raw):
            break
        if kind == family and raw[pos + 16] == 1:
            attr = pos + 20
            while attr + 4 <= pos + size:
                length, tag = struct.unpack_from("=HH", raw, attr)
                if length < 4 or attr + length > pos + size:
                    break
                if tag == 1 and length == 4 + ACPI_EVENT.size:
                    device, source, code, _ = ACPI_EVENT.unpack_from(raw, attr + 4)
                    device = device.partition(b"\0")[0]
                    source = source.partition(b"\0")[0]
                    known = device in ACPI_CLASSES
                    input_like = re.search(rb"key|input|kbd|hid|mouse|touch|evdev", device, re.I)
                    if device and code <= 255 and (known or not input_like):
                        category = device.decode() if known else "unknown"
                        if device.startswith(b"button/") and not input_like and not known:
                            category = "button/other"
                        event = {"class": category, "notification": f"{code:02X}"}
                        if device == b"wmi" and re.fullmatch(rb"PNP0C14:[0-9A-Fa-f]{2}", source):
                            event["bus"] = source.decode()
                        yield event
                attr += (length + 3) & ~3
        pos += (size + 3) & ~3


class Monitor:
    def __init__(self):
        self.sock = None
        self.status = "unavailable"
        try:
            info = subprocess.check_output(["/usr/bin/genl", "ctrl", "get", "name", "acpi_event"],
                                           text=True, timeout=4, stderr=subprocess.DEVNULL)
            family = re.search(r"\bID:\s*(0x[\da-fA-F]+|\d+)", info)
            group = re.search(r"ID-(0x[\da-fA-F]+|\d+)\s+name:\s*acpi_mc_group\b", info)
            if family and group:
                self.family = int(family[1], 0)
                self.sock = socket.socket(socket.AF_NETLINK, socket.SOCK_RAW, 16)
                self.sock.bind((0, 0))
                self.sock.setsockopt(270, 1, int(group[1], 0))
                self.sock.setblocking(False)
                self.status = "listening"
        except (OSError, subprocess.SubprocessError):
            self.close()

    def poll(self):
        found = []
        if self.sock:
            try:
                for _ in range(64):
                    raw, sender = self.sock.recvfrom(65536)
                    if sender[0] == 0:
                        found.extend(events(raw, self.family))
            except BlockingIOError:
                pass
            except OSError:
                self.status = "interrupted"
                self.close()
        return found

    def close(self):
        if self.sock:
            self.sock.close()
            self.sock = None


class EventSession:
    """Drain Netlink even during slow sensor reads and interactive prompts."""
    LIMIT = 4096

    def __init__(self):
        self.monitor = Monitor()
        self.start = time.clock_gettime(time.CLOCK_BOOTTIME)
        self.records = []
        self.dropped = 0
        self.context = {"phase": "inventory"}
        self.lock = threading.Lock()
        self.stop = threading.Event()
        self.worker = None
        if self.monitor.sock:
            self.worker = threading.Thread(target=self._listen, daemon=True)
            self.worker.start()

    def ms(self):
        return round(1000 * (time.clock_gettime(time.CLOCK_BOOTTIME) - self.start))

    def _listen(self):
        while not self.stop.wait(0.05):
            with self.lock:
                self._drain()
                if not self.monitor.sock:
                    return

    def _drain(self):
        for note in self.monitor.poll():
            if len(self.records) >= self.LIMIT:
                self.dropped += 1
            else:
                self.records.append({"session_ms": self.ms(), **self.context, **note})

    def mark(self, phase, test=None, attempt=None):
        with self.lock:
            self._drain()
            self.context = {"phase": phase}
            if test:
                self.context.update(test=test, attempt=attempt)
            return len(self.records), self.ms(), self.dropped

    def discard(self, first):
        with self.lock:
            del self.records[first:]

    def finish(self):
        self.stop.set()
        if self.worker:
            self.worker.join()
        try:
            self.mark("finished")
        finally:
            self.monitor.close()
        return {"schema": 1, "status": self.monitor.status, "duration_ms": self.ms(),
                "dropped": self.dropped, "events": self.records}


def comparison(events, boundaries):
    counts = {}
    for event in events:
        key = " ".join(filter(None, (event["class"], event.get("bus"), event["notification"])))
        row = counts.setdefault(key, {"before": 0, "action": 0, "after": 0})
        row[event["phase"]] += 1
    result = {}
    for index, phase in enumerate(("before", "action", "after")):
        first, start, lost = boundaries[index]
        last, end, total_lost = boundaries[index + 1]
        result[phase] = {"duration_ms": end - start, "count": last - first, "dropped": total_lost - lost}
    result["by_notification"] = counts
    return result


def ask(prompt, choices, default):
    while True:
        try:
            answer = input(prompt).strip().lower() or default
        except EOFError:
            return default
        if answer in choices:
            return answer


def yes(prompt):
    return ask(prompt + " [y/N] ", ("y", "n"), "n") == "y"


def observe(session, action, name, attempt):
    resume = name == "resume"
    print("Recording a baseline. Wait for the instruction.", flush=True)
    baseline = session.mark("before", name, attempt)
    if session.monitor.sock:
        time.sleep(2)
    paths, _ = sensors()
    fast = fast_paths(paths)
    before = sample(paths)
    active = session.mark("action", name, attempt)
    cursor = active[0]
    start = time.monotonic()
    boot = time.clock_gettime(time.CLOCK_BOOTTIME)
    log = []
    previous = before
    def capture(values, end=None):
        nonlocal previous, cursor
        delta = {k: values.get(k) for k in previous.keys() | values.keys()
                 if k not in previous or k not in values or previous[k] != values[k]}
        previous = values
        notes = session.records[cursor:end]
        cursor += len(notes)
        if delta or notes:
            log.append({"ms": round(1000 * (time.monotonic() - start)),
                        "changes": delta, "events": notes[:64], "events_truncated": len(notes) > 64})

    # Active time excludes sleep. Acknowledgement is independent of observed hardware changes.
    print(action, "Press Enter when done. Type s then Enter to discard this step.", flush=True)
    timeout = 120 if resume else 45
    last_full = start
    while time.monotonic() - start < timeout:
        if select.select([sys.stdin], [], [], 0.5)[0]:
            line = sys.stdin.readline()
            if not line or line.strip().lower() == "s":
                return {"status": "discarded"}
            break
        if time.monotonic() - last_full >= 4:
            capture(sample(paths))
            last_full = time.monotonic()
        else:
            capture(previous | sample(fast))
    else:
        return {"status": "timed out"}
    acknowledged = time.monotonic() - start
    settling = session.mark("after", name, attempt)
    for _ in range(5):
        capture(previous | sample(fast))
        time.sleep(0.5)
    after = sample(sensors()[0])
    end = session.mark("prompt")
    capture(after, end[0])
    stats = comparison(session.records[baseline[0]:end[0]], [baseline, active, settling, end])
    elapsed = time.monotonic() - start
    slept = time.clock_gettime(time.CLOCK_BOOTTIME) - boot - elapsed
    changed = sorted(k for k in before.keys() | after.keys() if before.get(k) != after.get(k))
    print(f"{len(changed)} changed readings.")
    if session.monitor.status == "listening":
        print("ACPI notifications (before / action / after):",
              " / ".join(str(stats[k]["count"]) for k in ("before", "action", "after")))
    if resume:
        print(f"Estimated time asleep: {max(0, round(slept))} seconds.")
    return {"status": "completed", "before": before, "after": after, "timeline": log,
            "acpi": stats,
            "changed": changed, "acknowledged_ms": round(acknowledged * 1000),
            "active_ms": round(elapsed * 1000), "sleep_ms": max(0, round(slept * 1000))}


# Test names and observations are fixed. No free text, keystrokes or exact timestamps.
STEPS = [
    ("idle", "Idle reference", "Leave the notebook idle for about five seconds.", None),
    ("profile", "Performance button", "Press the hardware profile button once. Wait for the indicator.",
     "Did the profile indicator change?"),
    ("keyboard_down", "Keyboard brightness down", "Lower keyboard brightness by one step using the laptop keys.",
     "Did the keyboard get dimmer?"),
    ("keyboard_up", "Keyboard brightness up", "Raise keyboard brightness by one step using the laptop keys.",
     "Did the keyboard get brighter?"),
    ("bar", "Light bar", "Use the dedicated light bar switch if available.",
     "Did the light bar change?"),
    ("display", "Display brightness", "Change display brightness by one step using the laptop keys.",
     "Did display brightness change?"),
    ("ac", "Battery operation", "Disconnect AC power only if the battery is charged and healthy.",
     "Did the laptop switch to battery?"),
    ("reconnect", "AC power", "Reconnect the power adapter.", "Did AC power return?"),
    ("special", "Other special button", "Press a dedicated laptop function button once. Avoid power and sleep.",
     "Did an indicator or setting change?"),
    ("resume", "Suspend and resume", "Note keyboard lighting. Suspend via the desktop, then wake the laptop.",
     "Did keyboard lighting return to its previous state?"),
]

RESTORE = {
    "profile": "Use the profile button to restore the original mode.",
    "keyboard_down": "Use the brightness keys to restore the original level.",
    "keyboard_up": "Use the brightness keys to restore the original level.",
    "bar": "Restore the original light bar state.",
    "display": "Restore the original display brightness.",
    "ac": "Reconnect the power adapter.",
    "special": "Restore any setting changed by the special button.",
}


def guided(data, session):
    print("Optional tests. Skip unavailable controls. Save your work first.\n"
          "Use only the normal laptop controls. No stress test is required.\n"
          "Start on AC. Remember the original settings and restore them after each test.")
    if not session.monitor.sock:
        print("Sensor observations still work. Linux genl and ACPI multicast access enable event tracking.")
    pending = set()
    try:
        for name, title, action, question in STEPS:
            if name == "reconnect" and "ac" not in pending:
                continue
            if name == "resume":
                print("Save all work. Skip suspend if your laptop has trouble waking.")
            if name == "ac":
                print("Skip if already on battery, charging is unreliable or the battery is low.")
            for attempt in range(1, 4):
                choice = ask(f"{title} ({attempt}) [r]un / [s]kip / [q]uit tests [s] ", ("r", "s", "q"), "s")
                if choice != "r":
                    if attempt == 1:
                        data["tests"].append({"test": name, "status": "skipped"})
                    if choice == "q":
                        return
                    break
                if name in RESTORE:
                    pending.add(name)
                first = session.mark("prompt")[0]
                try:
                    result = observe(session, action, name, attempt)
                except KeyboardInterrupt:
                    session.mark("prompt")
                    session.discard(first)
                    raise
                if result["status"] != "completed":
                    session.mark("prompt")
                    session.discard(first)
                result.update(test=name, attempt=attempt)
                data["tests"].append(result)
                if result["status"] == "completed" and question:
                    answer = ask(question + " [y/n/unsure] ", ("y", "n", "unsure"), "unsure")
                    result["user_observation"] = answer
                if name != "profile" or attempt == 3 or not yes("Record another profile button press?"):
                    break
            if name in ("profile", "bar", "display") and name in pending:
                print(RESTORE[name])
            if name == "keyboard_up" and pending.intersection(("keyboard_down", "keyboard_up")):
                print(RESTORE[name])
            if name == "reconnect" and "ac" in pending:
                print("Check that AC power is connected before continuing.")
    finally:
        if pending:
            print("Before leaving, check the following:")
            for reminder in dict.fromkeys(RESTORE[k] for k in RESTORE if k in pending):
                print(" *", reminder)


def summary(data):
    report = ["XMG hardware report", ""]
    report.extend(f"{k}: {v or 'unavailable'}" for k, v in data["dmi"].items())
    report += [f"CPU: {data['cpu'] or 'unavailable'}",
               f"WMI interfaces: {len(data['wmi'])}", f"ACPI events: {data['event_monitor']}",
               f"ACPI tables: {len(data['acpi_tables'])}",
               f"Readable sensor fields: {sum(v is not None for v in data['baseline'].values())}",
               "", "Guided observations"]
    if "acpi_session" in data:
        stats = data["acpi_session"]
        report.insert(-2, f"Session notifications in acpi-events.json: {stats['recorded']} recorded, {stats['dropped']} dropped")
    for row in data["tests"]:
        report.append(f"{row['test']}: {row['status']}")
        if row["status"] == "completed":
            stats = row["acpi"]
            if data["event_monitor"] == "listening":
                report.append("  ACPI notifications (before / action / after): " +
                              " / ".join(str(stats[k]["count"]) for k in ("before", "action", "after")))
                for label, counts in sorted(stats["by_notification"].items()):
                    report.append("    " + label + ": " + " / ".join(str(counts[k]) for k in ("before", "action", "after")))
            else:
                report.append("  ACPI notifications unavailable or incomplete.")
            if "user_observation" in row:
                question = next(step[3] for step in STEPS if step[0] == row["test"])
                report.append(f"  {question} {row['user_observation']}")
            for key in row["changed"]:
                report.append(f"  {key}: {row['before'].get(key)} -> {row['after'].get(key)}")
    report += ["", "See report.json for sensor data, relative times and notifications.",
               "Missing fields or null values mean unavailable. A notification alone cannot identify a mode.",
               "Readings can change for unrelated reasons. No driver compatibility is implied."]
    return "\n".join(report) + "\n"


def save(data, parent, acpi):
    folder = Path(tempfile.mkdtemp(prefix="xmg-report-", dir=parent))
    files = {"summary.txt": summary(data), "report.json": json.dumps(data, sort_keys=True, indent=2) + "\n",
             "acpi-events.json": json.dumps(acpi, sort_keys=True, indent=2) + "\n"}
    archive = folder / "xmg-report.zip"
    with zipfile.ZipFile(archive, "x", compression=zipfile.ZIP_DEFLATED) as z:
        for name, text in files.items():
            (folder / name).write_text(text, encoding="utf-8")
            # No local filenames, ownership or collection time in archive metadata.
            z.writestr(zipfile.ZipInfo(name), text.encode(), compress_type=zipfile.ZIP_DEFLATED)
    return archive


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--inventory-only", action="store_true", help="No prompts, sudo, guided tests or browser")
    parser.add_argument("--output", type=Path, default=Path.cwd(), help="Existing local directory for the private report folder")
    args = parser.parse_args()
    if sys.platform != "linux" or os.geteuid() == 0:
        parser.error("Run as a regular Linux user without sudo.")
    print("Collecting hardware data and ACPI notifications locally. No serials, system UUID, network addresses or typed keys.")
    data = None
    session = EventSession()
    try:
        data = inventory()
        session.mark("prompt")
        data["event_monitor"] = session.monitor.status
        print(summary(data).split("Guided observations")[0])
        if not args.inventory_only:
            if any(not row["sha256"] for row in data["acpi_tables"].values()) and yes(
                    "Use sudo to calculate DSDT/SSDT hashes? Only checksums and sizes are saved."):
                table_hashes(data["acpi_tables"])
            if yes("Run the optional guided hardware tests?"):
                guided(data, session)
    except KeyboardInterrupt:
        if data is None:
            raise
        print("\nStopped. Saving the inventory and completed observations.")
        args.inventory_only = True
    finally:
        acpi = session.finish()
    data["event_monitor"] = acpi["status"]
    data["acpi_session"] = {"recorded": len(acpi["events"]), "dropped": acpi["dropped"]}
    archive = save(data, args.output, acpi)
    print(f"Local report: {archive}\nReview summary.txt, report.json and acpi-events.json before sharing.")
    if not args.inventory_only and yes("Open a public GitHub issue form to help me add support? No report is sent."):
        print("Review the report first. Attach the ZIP manually only if you want to make it public.")
        try:
            subprocess.run(["xdg-open", ISSUE], check=True, timeout=15)
        except (OSError, subprocess.SubprocessError):
            print("Open this link manually:", ISSUE)


if __name__ == "__main__":
    try:
        main()
    except (OSError, KeyboardInterrupt) as exc:
        sys.exit(f"Diagnostics stopped ({type(exc).__name__}). Check output directory permissions.")
