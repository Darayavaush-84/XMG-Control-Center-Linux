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

VERSION = "1.0"
MODES = ("basic", "advanced", "extended")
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
        try:
            name = link.readlink().name
        except OSError:
            return None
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


# Only retain recognised ACPI names, never AML bodies or arbitrary firmware strings.
ACPI_NAMES = re.compile(rb"WM[A-Z0-9]{2}|W[EQ][0-9A-F]{2}|[RW]KBC|OEM[FG]|_Q[0-9A-F]{2}|"
                        rb"_PTS|_WAK|_S[0345]D|_B(IF|IX|ST|TP|CL|CM|QC)|_PSR|_F(IF|SL|ST)|_TMP")


def acpi_structure(raw, name):
    """Conservative scan for simple MethodOp declarations. Does not evaluate AML."""
    if (len(raw) < 36 or raw[:4] != name[:4].encode() or
            int.from_bytes(raw[4:8], "little") != len(raw) or sum(raw) % 256):
        return {"status": "invalid header or checksum"}
    found = set()
    for match in re.finditer(rb"\x14", raw[36:]):
        pos = 36 + match.start() + 1
        if pos >= len(raw):
            continue
        lead = raw[pos]
        count = lead >> 6
        if count and lead & 0x30:
            continue
        size = lead & (15 if count else 63)
        for i, byte in enumerate(raw[pos + 1:pos + 1 + count]):
            size |= byte << (4 + 8 * i)
        start = pos + 1 + count
        end = pos + size
        if raw[start:start + 1] == b"\\":
            start += 1
        if end > len(raw) or start + 5 > end:
            continue
        method = raw[start:start + 4]
        if ACPI_NAMES.fullmatch(method):
            found.add((method.decode(), raw[start + 4] & 7))
    return {"status": "scanned", "method_candidates": [
        {"name": key, "arguments": args} for key, args in sorted(found)]}


def inspect_tables(data, privileged=False):
    for name, row in data.items():
        if not re.fullmatch(r"(?:DSDT|SSDT[0-9]*)", name):
            continue
        path = SYS / "firmware/acpi/tables" / name
        limit = 4 * 1024 * 1024
        if not 36 <= row["size"] <= limit:
            row["status"] = "unsupported size"
            continue
        try:
            with path.open("rb") as f:
                raw = f.read(limit + 1)
        except OSError:
            row["status"] = "unavailable"
            if not privileged:
                continue
            try:
                # The only privileged operation is a bounded read of a fixed sysfs file.
                raw = subprocess.check_output(["/usr/bin/sudo", "/usr/bin/head", "-c", str(limit + 1),
                                               "--", str(path)], timeout=90)
            except (OSError, subprocess.SubprocessError):
                print("Access unavailable. Continuing without additional privileged reads.")
                privileged = False
                continue
        if len(raw) == row["size"]:
            row["sha256"] = hashlib.sha256(raw).hexdigest()
            row.update(acpi_structure(raw, name))
        else:
            row["status"] = "incomplete"


def hid_layout(raw):
    """Count declared bits per report ID and direction, without opening hidraw."""
    pos, bits, count, number = 0, 0, 0, 0
    stack, totals = [], {}
    kinds = {0x80: "input", 0x90: "output", 0xb0: "feature"}
    while pos < len(raw):
        prefix = raw[pos]
        pos += 1
        if prefix == 0xfe:  # Long item
            if pos + 2 > len(raw) or pos + 2 + raw[pos] > len(raw):
                return None
            pos += 2 + raw[pos]
            continue
        length = (0, 1, 2, 4)[prefix & 3]
        if pos + length > len(raw):
            return None
        value = int.from_bytes(raw[pos:pos + length], "little")
        pos += length
        tag = prefix & 0xfc
        if tag == 0x74:
            bits = value
        elif tag == 0x94:
            count = value
        elif tag == 0x84:
            if not 1 <= value <= 255:
                return None
            number = value
        elif tag == 0xa4:
            if len(stack) >= 32:
                return None
            stack.append((bits, count, number))
        elif tag == 0xb4:
            if not stack:
                return None
            bits, count, number = stack.pop()
        elif tag in kinds:
            key = number, kinds[tag]
            totals[key] = totals.get(key, 0) + bits * count
            if not 0 < totals[key] <= 524288:
                return None
    if stack or not totals:
        return None
    return [{"id": n, "type": direction, "payload_bits": length,
             "wire_bytes": (length + 7) // 8 + int(n != 0)}
            for (n, direction), length in sorted(totals.items())]


def endpoints(interface):
    return [fields(ep, "bEndpointAddress direction type wMaxPacketSize bInterval")
            for ep in nodes(interface, r"ep_[0-9a-fA-F]{2}")]


def wmi():
    interfaces = []
    for node in nodes(SYS / "bus/wmi/devices", GUID + r"(?:-\d+)?"):
        # GUIDs describe firmware interfaces, never the machine's DMI UUID.
        bus = next((s for s in node.resolve().parts if re.fullmatch(r"PNP0C14:[0-9A-Fa-f]{2}", s)), None)
        interfaces.append({"guid": node.name[:36], "bus": bus, "driver": driver(node),
                           **fields(node, "instance_count notify_id object_id expensive")})
    return interfaces


def devices(detailed=False):
    pci, keyboards, hid = [], [], []
    for p in nodes(SYS / "bus/pci/devices", r"[a-fA-F0-9:.]+"):
        kind = read(p / "class", "0x[0-9a-fA-F]{6}")
        if kind and kind[2:4] in ("03", "06", "0c", "11"):
            pci.append({"driver": driver(p), **fields(p, "class vendor device revision subsystem_vendor subsystem_device")})
    for p in nodes(SYS / "bus/usb/devices", r"\d+-[\d.]+"):
        # Limit the report to ITE lighting controllers and fixed internal HID devices.
        interfaces = []
        if read(p / "idVendor") != "048d" and read(p / "removable") != "fixed":
            continue
        for i in sorted(p.glob(p.name + ":*")):
            if read(i / "bInterfaceClass") != "03":
                continue
            interface = fields(i, "bInterfaceNumber bInterfaceSubClass bInterfaceProtocol")
            if detailed:
                interface["endpoints"] = endpoints(i)
            interfaces.append(interface)
        if read(p / "idVendor") == "048d" or (interfaces and read(p / "removable") == "fixed"):
            keyboards.append({**fields(p, "idVendor idProduct bcdDevice"), "interfaces": interfaces})
    for p in nodes(SYS / "bus/hid/devices", r"0003:048[Dd]:[0-9a-fA-F]{4}\.[0-9a-fA-F]+"):
        descriptor = p / "report_descriptor"
        item = {"product": p.name[10:14], "driver": driver(p), "descriptor_sha256": digest(descriptor)}
        if detailed:
            try:
                with descriptor.open("rb") as f:
                    raw = f.read(65537)
                item["reports"] = hid_layout(raw) if len(raw) <= 65536 else None
            except OSError:
                item["reports"] = None
        hid.append(item)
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


def inventory(mode="basic"):
    paths, details = sensors()
    data = {"schema": 2, "diagnostic_version": VERSION, "mode": mode, "kernel": kernel(), "dmi": fields(SYS / "class/dmi/id", DMI),
            "cpu": cpu_model(), "platform": platform_details(), "devices": devices(mode != "basic"), "acpi_tables": tables(), "wmi": wmi(),
            "modules": {m: read(SYS / "module" / m / "version") or "loaded"
                        for m in MODULES if (SYS / "module" / m).is_dir()},
            "sleep_modes": read(SYS / "power/mem_sleep", r"[a-zA-Z0-9 \[\]]+"),
            "hotkeys": hotkeys(), "interfaces": details, "baseline": sample(paths),
            "event_monitor": "not requested", "tests": []}
    if mode != "basic":
        data["measurements"] = metrics(sample(live_paths()))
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


def live_paths():
    paths, _ = sensors()
    for node in nodes(SYS / "devices/system/cpu/cpufreq", r"policy[0-9]+"):
        path = node / "scaling_cur_freq"
        if path.is_file():
            paths[node.name + ".frequency_khz"] = path
    for card in nodes(SYS / "class/drm", r"card[0-9]+"):
        for attr in ("gt_cur_freq_mhz", "gt_act_freq_mhz", "device/gpu_busy_percent"):
            path = card / attr
            if path.is_file():
                paths[card.name + "." + path.name] = path
    for cap in nodes(SYS / "class/powercap", r"(intel|amd)-rapl:[0-9]+"):
        for attr in ("energy_uj", "max_energy_range_uj"):
            path = cap / attr
            if path.is_file():
                paths[cap.name + "." + attr] = path
    return paths


def metrics(values, previous=None, elapsed=0):
    """Normalise public sysfs units. Cumulative energy counters stay local."""
    results = {}
    frequencies = []
    for key, raw in values.items():
        if not raw or not re.fullmatch(r"-?[0-9]{1,18}", raw):
            continue
        value = int(raw)
        if key.endswith(".frequency_khz"):
            frequencies.append(value / 1000)
        elif re.search(r"\.temp[0-9]+_input$", key):
            results[key + "_c"] = value / 1000
        elif re.search(r"\.fan[0-9]+_input$", key):
            results[key + "_rpm"] = value
        elif key.endswith(("_power_limit_uw", ".power_now")) or re.search(r"\.power[0-9]+_(cap|average)$", key):
            results[key + "_watts"] = round(value / 1e6, 3)
        elif key.endswith(("_freq_mhz", ".gpu_busy_percent", ".capacity")):
            results[key] = value
        elif key.endswith(".energy_uj") and elapsed > 0 and previous:
            prior = previous.get(key)
            if not prior or not prior.isdecimal():
                continue
            delta = value - int(prior)
            domain = key.rsplit(".", 1)[0]
            if delta < 0:
                modulus = values.get(domain + ".max_energy_range_uj")
                if not modulus or not modulus.isdecimal():
                    continue
                delta += int(modulus)
            watts = delta / 1e6 / elapsed
            if 0 <= watts <= 1000:
                results[domain + ".mean_watts"] = round(watts, 3)
    if frequencies:
        results["cpu.mean_policy_mhz"] = round(sum(frequencies) / len(frequencies), 1)
    return results


def long_observation(session, name, attempt, seconds):
    print(f"Watching temperatures, fan speeds and power for {seconds // 60} min. "
          "Press Enter to finish early. No load is generated.", flush=True)
    start = session.mark("monitor", name, attempt)
    paths = live_paths()
    points, last, last_time = [], None, 0
    now = time.monotonic()
    deadline = now + seconds
    while True:
        values = sample(paths)
        stamp = time.monotonic()
        point = metrics(values, last, stamp - last_time)
        points.append({"ms": round((stamp - now) * 1000), "values": point})
        last, last_time = values, stamp
        remaining = deadline - stamp
        if remaining <= 0:
            break
        if select.select([sys.stdin], [], [], min(5, remaining))[0]:
            sys.stdin.readline()
            break
    end = session.mark("prompt")
    ranges = {}
    for point in points:
        for key, value in point["values"].items():
            stats = ranges.setdefault(key, {"min": value, "max": value})
            stats.update(min=min(stats["min"], value), max=max(stats["max"], value))
    return {"duration_ms": end[1] - start[1], "notifications": end[0] - start[0],
            "samples": points, "ranges": ranges}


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
    ("keyboard_off", "Keyboard lighting off", "Use the normal keyboard shortcut to switch off the lighting.",
     "Did the keyboard lighting switch off?"),
    ("keyboard_on", "Keyboard lighting on", "Use the normal shortcut to restore the previous brightness.",
     "Did the keyboard lighting return?"),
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
    "keyboard_off": "Restore the original keyboard lighting.",
    "keyboard_on": "Restore the original keyboard lighting.",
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
            extended = data.get("mode") == "extended"
            if name == "resume" and not extended:
                continue
            if name == "profile":
                print("Repeat for the complete profile cycle if possible. Stop when the initial profile returns.")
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
                if extended and result["status"] == "completed" and name in ("idle", "profile"):
                    duration = ask("Monitor this state for [2], [5] or [10] minutes, or [s]kip [s] ",
                                   ("2", "5", "10", "s"), "s")
                    if duration != "s":
                        result["monitoring"] = long_observation(session, name, attempt, 60 * int(duration))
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


def assessment(data):
    dmi = data["dmi"]
    e20 = {"sys_vendor": "SchenkerTechnologiesGmbH", "product_name": "XMG NEO (CML/E20)",
           "board_vendor": "NB02", "board_name": "GMxMPxW", "bios_version": "N.1.06",
           "ec_firmware_release": "1.18"}
    mismatch = [field for field in e20 if dmi.get(field) and dmi[field] != e20[field]]
    missing = [field for field in e20 if not dmi.get(field)]
    baseline = data["baseline"]
    def available(pattern):
        return any(re.search(pattern, k) and v is not None for k, v in baseline.items())
    methods = sorted({m["name"] for t in data["acpi_tables"].values()
                      for m in t.get("method_candidates", [])})
    ite = data["devices"]["internal_usb_or_ite"]
    result = {
        "E20 board and firmware": "different" if mismatch else "incomplete" if missing else "match",
        "E20 WMI interface": any(i["guid"].upper() == E20 for i in data["wmi"]),
        "ITE 048d:6004 revision 0003": any([i.get(k) for k in ("idVendor", "idProduct", "bcdDevice")]
                                            == ["048d", "6004", "0003"] for i in ite),
        "Fan RPM readings": available(r"\.fan[0-9]+_input$"),
        "CPU power limits": available(r"_power_limit_uw$"),
        "GPU adapter": any((p.get("class") or "").startswith("0x03") for p in data["devices"]["pci_controllers"]),
        "Keyboard brightness readings": available(r"^keyboard[0-9]+\.brightness$"),
        "Battery charge thresholds": available(r"charge_control_.*_threshold$"),
    }
    profiles = [r for r in data["tests"] if r["test"] == "profile" and r["status"] == "completed"]
    if profiles:
        result["Profile tests with WMI notifications"] = sum(
            any(k.startswith("wmi ") and (v["action"] or v["after"])
                for k, v in r["acpi"]["by_notification"].items()) for r in profiles)
        result["Profile tests completed"] = len(profiles)
    return {"observations": result, "different_fields": mismatch, "missing_fields": missing,
            "acpi_method_candidates": methods, "driver_compatibility": "not established"}


def summary(data):
    report = [f"XMG Hardware Diagnostic Tool {VERSION} | {data['mode'].title()}", ""]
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
            if "monitoring" in row:
                series = row["monitoring"]
                report.append(f"  Monitoring: {len(series['samples'])} samples over {series['duration_ms'] / 1000:.1f} s")
                for key, stats in sorted(series["ranges"].items()):
                    report.append(f"    {key}: {stats['min']} to {stats['max']}")
            for key in row["changed"]:
                report.append(f"  {key}: {row['before'].get(key)} -> {row['after'].get(key)}")
    if "assessment" in data:
        info = data["assessment"]
        report += ["", "Hardware observations"]
        for key, value in info["observations"].items():
            if isinstance(value, bool):
                value = "detected" if value else "not observed"
            report.append(f"{key}: {value}")
        for key in ("different_fields", "missing_fields", "acpi_method_candidates"):
            if info[key]:
                report.append(key.replace("_", " ").capitalize() + ": " + ", ".join(info[key]))
        report.append("Matching fields do not establish driver compatibility. ACPI candidates are unverified.")
    report += ["", "See report.json for sensor data, relative times and notifications.",
               "Missing fields or null values mean unavailable. A notification alone cannot identify a mode.",
               "Readings can change for unrelated reasons. No driver compatibility is implied."]
    return "\n".join(report) + "\n"


PRIVATE = re.compile(r"(?:[a-z0-9._%+-]+@[a-z0-9.-]+\.[a-z]{2,}|/home/|/Users/|"
                     r"(?:[0-9a-f]{2}[:-]){5}[0-9a-f]{2}|\b(?:[0-9]{1,3}\.){3}[0-9]{1,3}\b|"
                     r"\b(?:serial|uuid|asset tag)\b|" + GUID + ")", re.I)


def privacy_check(value, key=""):
    """Fail closed before creating any files, even for unexpected firmware fields."""
    if isinstance(value, dict):
        for name, child in value.items():
            privacy_check(name)
            privacy_check(child, name)
    elif isinstance(value, list):
        for child in value:
            privacy_check(child)
    elif isinstance(value, str):
        if key == "guid" and re.fullmatch(GUID, value):
            return
        if PRIVATE.search(value) or any(ord(c) < 32 for c in value):
            raise ValueError("Unexpected identifying field in diagnostic data")


def save(data, parent, acpi):
    metadata = {"diagnostic_version": VERSION, "mode": data["mode"]}
    data.update(metadata)
    data["assessment"] = assessment(data)
    acpi = {**acpi, **metadata}
    privacy_check(data)
    privacy_check(acpi)
    files = {"summary.txt": summary(data), "report.json": json.dumps(data, sort_keys=True, indent=2) + "\n",
             "acpi-events.json": json.dumps(acpi, sort_keys=True, indent=2) + "\n"}
    folder = Path(tempfile.mkdtemp(prefix="xmg-report-", dir=parent))
    archive = folder / "xmg-report.zip"
    with zipfile.ZipFile(archive, "x", compression=zipfile.ZIP_DEFLATED) as z:
        z.comment = f"XMG Hardware Diagnostic Tool {VERSION} | {data['mode']}".encode("ascii")
        for name, text in files.items():
            (folder / name).write_text(text, encoding="utf-8")
            # No local filenames, ownership or collection time in archive metadata.
            z.writestr(zipfile.ZipInfo(name), text.encode(), compress_type=zipfile.ZIP_DEFLATED)
    return archive


def mode_menu():
    model = read(SYS / "class/dmi/id/product_name") or "Unknown model"
    print(f"\n{model} | Linux {kernel()['version'] or ''}\n"
          "\n[1] Basic       Hardware inventory only (about 30 seconds)"
          "\n[2] Advanced    Inventory, ACPI and HID analysis, guided tests (5 to 10 min)"
          "\n[3] Extended    Advanced plus monitoring and suspend/resume (15 to 30 min)"
          "\n[0] Exit\n"
          "\nAdvanced is recommended. Times depend on the tests you choose.")
    choice = ask("Your choice [2] ", ("0", "1", "2", "3"), "2")
    return None if choice == "0" else MODES[int(choice) - 1]


def report_menu(data):
    print("\nA report helps me assess compatibility. It does not guarantee support.")
    while True:
        print("\n[1] View report    [2] Open GitHub support request    [3] Exit")
        option = ask("Your choice [3] ", ("1", "2", "3"), "3")
        if option == "3":
            return
        if option == "1":
            print(summary(data))
            continue
        if not yes("Open a public issue form? No files will be attached automatically."):
            continue
        print("Review all files first. Attach the ZIP manually only if you want to make it public.")
        try:
            subprocess.run(["xdg-open", ISSUE], check=True, timeout=15)
        except (OSError, subprocess.SubprocessError):
            print("Open this link manually:", ISSUE)
        return


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--version", action="version", version=f"XMG Hardware Diagnostic Tool {VERSION}")
    selection = parser.add_mutually_exclusive_group()
    selection.add_argument("--inventory-only", action="store_true", help="Basic without prompts, sudo or browser")
    selection.add_argument("--mode", choices=MODES, help="Skip the mode selection menu")
    parser.add_argument("--output", type=Path, default=Path.cwd(), help="Existing local directory for the private report folder")
    args = parser.parse_args()
    if sys.platform != "linux" or os.geteuid() == 0:
        parser.error("Run as a regular Linux user without sudo.")
    if not args.output.is_dir() or not os.access(args.output, os.W_OK | os.X_OK):
        parser.error("Choose an existing writable output directory with --output.")
    print(f"XMG Hardware Diagnostic Tool {VERSION} | Linux\n"
          "Local report only. No serial numbers, system UUIDs, network addresses or typed keys.\n"
          "No firmware writes or automatic setting changes. Skip any optional test.\n"
          "Nothing is uploaded automatically. Review the report before sharing.")
    mode = "basic" if args.inventory_only else args.mode or mode_menu()
    if not mode:
        return
    print(f"\n{mode.title()} | Collecting hardware details and ACPI notifications...", flush=True)
    data = None
    session = EventSession()
    try:
        data = inventory(mode)
        session.mark("prompt")
        data["event_monitor"] = session.monitor.status
        print(summary(data).split("Guided observations")[0])
        if mode != "basic":
            tables = data["acpi_tables"]
            restricted = any(not row["sha256"] for row in tables.values())
            privileged = restricted and yes(
                "Allow sudo to read DSDT/SSDT tables for offline analysis? Raw tables stay in memory.")
            inspect_tables(tables, privileged)
            scanned = sum(row.get("status") == "scanned" for row in tables.values())
            print(f"ACPI structural scan: {scanned} of {len(tables)} tables available.")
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
    if not args.inventory_only:
        report_menu(data)


if __name__ == "__main__":
    try:
        main()
    except ValueError:
        sys.exit("A field failed validation. No report was shared.")
    except (OSError, KeyboardInterrupt) as exc:
        sys.exit(f"Diagnostics stopped ({type(exc).__name__}). Check output directory permissions.")
