"""Backend locale per l'interfaccia luci ITE 8291 rev. 0003 su Linux x86_64."""

import fcntl
import hashlib
import json
import os
import stat
import sys
import time
from pathlib import Path

DESCRIPTOR = "60344aa7c3413e1b628ccc39923b2dcf6958c9f2bf680f1a7c09d6bc14e14900"


def matches(node):
    try:
        hid = (node / "device").resolve(strict=True)
        iface = hid.parent
        usb = iface.parent
        return (
            [
                (usb / key).read_text().strip()
                for key in ("idVendor", "idProduct", "bcdDevice")
            ]
            == ["048d", "6004", "0003"]
            and (iface / "bInterfaceNumber").read_text().strip() == "01"
            and (iface / "bInterfaceProtocol").read_text().strip() == "00"
            and (iface / "driver").resolve().name == "usbhid"
            and hashlib.sha256((hid / "report_descriptor").read_bytes()).hexdigest()
            == DESCRIPTOR
        )
    except OSError:
        return False


def open_lights():
    nodes = [p for p in Path("/sys/class/hidraw").glob("hidraw[0-9]*") if matches(p)]
    if len(nodes) != 1:
        raise RuntimeError("Interfaccia ITE non identificata in modo univoco")
    node = nodes[0]
    fd = os.open("/dev/" + node.name, os.O_RDWR | os.O_CLOEXEC | os.O_NOFOLLOW)
    try:
        device = os.fstat(fd)
        devno = f"{os.major(device.st_rdev)}:{os.minor(device.st_rdev)}"
        if (
            not stat.S_ISCHR(device.st_mode)
            or devno != (node / "dev").read_text().strip()
            or not matches(node)
        ):
            raise RuntimeError("Dispositivo cambiato")
        fcntl.flock(fd, fcntl.LOCK_NB | fcntl.LOCK_EX)
        return fd
    except BaseException:
        os.close(fd)
        raise


def feature(fd, *data):
    packet = bytearray([0, *data, *([0] * (8 - len(data)))])
    if fcntl.ioctl(fd, 0xC0094806, packet) not in (8, 9):
        raise OSError("Invio incompleto")


def effect(fd):
    feature(fd, 136)
    packet = bytearray(9)
    n = fcntl.ioctl(fd, 0xC0094807, packet)
    if n not in (8, 9) or (n == 9 and packet[0] != 0):
        raise OSError(f"Risposta incompleta ({n})")
    return bytes(packet[1:] if n == 9 else packet[:8])


def brightness(fd, level):
    if not 0 <= level <= 50:
        raise ValueError("Livello non valido")
    feature(fd, 9, 2, level)
    time.sleep(0.20)
    return effect(fd)


# ITE 8291 rev. 0003. Levels 0 and 36 were observed on the E20.
# Only the brightness byte may vary, and only on the initial read.
WAKE_DARK = bytes.fromhex("88 00 05 05 00 08 01 00")
# Cold power-on on GMxMPxW. 0x24 did not establish that the LEDs were lit.
# Restrict this exception to the exact initial report in the boot service.
COLD_START = bytes.fromhex("88 00 05 f0 24 08 01 00")


def validate(raw, *, initial=False):
    if len(raw) != 8:
        raise OSError("Risposta ITE incompleta")
    if (initial and raw[:4] == WAKE_DARK[:4] and raw[5:] == WAKE_DARK[5:]
            and raw[4] <= 50):
        return raw
    if (
        raw[0] not in (136, 8)
        or raw[1] not in (1, 2, 3)
        or not 0 <= raw[4] <= 50
    ):
        # Only the lighting feature report goes to the diagnostic channel.
        # A rejected reply never produces a usable state on stdout.
        raise OSError(json.dumps({"after_write": not initial, "bytes": list(raw)}))
    return raw


def rgb_row(rgb):
    if len(rgb) != 3 or any(not 0 <= value <= 255 for value in rgb):
        raise ValueError("Colore non valido")
    red, green, blue = rgb
    return bytes([0] + [blue] * 21 + [green] * 21 + [red] * 21 + [0])


def static_color(fd, rgb, level):
    row = rgb_row(rgb)
    if not 1 <= level <= 50:
        raise ValueError("Livello non valido")
    feature(fd, 8, 2, 51, 0, level, 0, 0, 0)
    for index in range(6):
        feature(fd, 22, 0, index)
        if os.write(fd, row) != len(row):
            raise OSError("Riga RGB incompleta")
    time.sleep(0.15)
    after = validate(effect(fd))
    if after[1] not in (2, 3) or after[2] != 51 or after[4] != level:
        raise OSError("Il controller non conferma la modalità RGB")
    return after


def effect_packet(mode, level, speed, color, direction):
    """Only built-in, volatile modes on the verified revision 0003."""
    if mode not in (2, 3, 4, 5, 6, 9, 10, 14, 17) or not 1 <= level <= 50:
        raise ValueError("Effetto o luminosità non validi")
    if not 0 <= speed <= 10 or (mode == 5 and speed != 0):
        raise ValueError("Velocità non valida")
    if mode in (3, 5, 9):
        if color != 0:
            raise ValueError("Colore non applicabile")
    elif not 1 <= color <= 8:
        raise ValueError("Colore non valido")
    if (mode == 3 and not 1 <= direction <= 4) or (mode != 3 and direction != 0):
        raise ValueError("Direzione non valida")
    return (8, 2, mode, speed, level, color, direction, 0)


def level_args(state, level, style):
    # A normal zero retains its mode. Control zero here has passed the
    # exact initial-report filter. A level-only write can leave it in reset
    # format even at 50/50, so initialize the known style in one operation.
    if not 1 <= int(level) <= 50:
        raise ValueError("Livello non valido")
    if not style:
        return ["level", level]
    if len(style) == 4 and style[0] == "rgb":
        command = [*style, level]
    elif len(style) == 5 and style[0] == "effect":
        command = [*style[:2], level, *style[2:]]
    else:
        raise ValueError("Stile non valido")
    return command if state[1] == 0 else ["level", level]


def operate(fd, args):
    raw = effect(fd)
    if args == ["boot-read"] and raw == COLD_START:
        return raw
    state = validate(raw, initial=True)
    if args in (["read"], ["boot-read"]):
        return state
    if len(args) >= 2 and args[0] in ("resume", "resume-battery"):
        if state[1] == 1 or state[4] != 0:
            return state
        expected = "1" if args[0] == "resume" else "0"
        if Path("/sys/class/power_supply/AC0/online").read_text().strip() != expected:
            return state
        args = level_args(state, args[1], args[2:])
    elif len(args) >= 2 and args[0] == "manual-level":
        args = level_args(state, args[1], args[2:])
    return apply_checked(fd, state, args)


def apply_checked(fd, state, args):
    # The caller validated this report and still holds the same HID lock.
    if args == ["off"] or (len(args) == 2 and args[0] == "level"):
        level = 0 if args == ["off"] else int(args[1])
        if args[0] == "level" and level == 0:
            raise ValueError("Livello non valido")
        if state[1] == 1:
            raise OSError("Tastiera spenta")
        after = validate(brightness(fd, level))
        if after[1] == 1 or after[4] != level or after[2] != state[2]:
            raise OSError("Livello non confermato")
        return after
    if len(args) == 6 and args[0] == "effect":
        packet = effect_packet(*(int(value) for value in args[1:]))
        feature(fd, *packet)
        time.sleep(0.20)
        after = validate(effect(fd))
        if after[1] not in (2, 3) or after[2:7] != bytes(packet[2:7]):
            raise OSError("Effetto non confermato dal controller")
        return after
    if len(args) == 5 and args[0] == "rgb":
        return static_color(fd, [int(q) for q in args[1:4]], int(args[4]))
    raise ValueError("Operazione sconosciuta")


def main(args):
    if os.getuid() == 0:
        raise PermissionError("Usare la sessione utente")
    # Stesso blocco esclusivo del servizio XMG Backlight.
    lock = Path.home() / ".config/backlight-linux/hardware.lock"
    lock.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
    with os.fdopen(
        os.open(lock, os.O_CREAT | os.O_RDWR | os.O_NOFOLLOW | os.O_CLOEXEC, 0o600),
        "r+b",
    ) as guard:
        fcntl.flock(guard, fcntl.LOCK_NB | fcntl.LOCK_EX)
        fd = open_lights()
        try:
            state = operate(fd, args)
        finally:
            os.close(fd)
    print(
        json.dumps(
            {
                "power": state[1] != 1 and state[4] > 0,
                "can_dim": state[1] != 1,
                "level": state[4],
                "mode": state[2],
                "speed": state[3],
                "color": state[5],
                "direction": state[6],
            }
        )
    )


if __name__ == "__main__":
    try:
        main(sys.argv[1:])
    except (OSError, ValueError, RuntimeError) as err:
        sys.exit(str(err))
