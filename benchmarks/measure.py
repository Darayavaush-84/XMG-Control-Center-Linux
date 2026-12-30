"""Record offscreen FPS, individual frame times and power. Never change a profile."""
import argparse
import json
import math
import os
from pathlib import Path
import statistics
import subprocess as sp
import time

LIMITS = {"balanced": (35, 60), "enthusiast": (55, 80), "overboost": (120, 120)}
RAPL = Path("/sys/class/powercap/intel-rapl:0")
CPU = Path("/sys/devices/system/cpu/cpu0")
AC = Path("/sys/class/power_supply/AC0/online")


def text(path):
    return path.read_text(encoding="ascii").strip()


def require(ok, message):
    if not ok:
        raise RuntimeError(message)


def profile():
    node, = Path("/sys/bus/wmi/drivers/xmg-e20").glob("ABBC0F6F-*")
    mode, fan, access = text(node / "xmg_status").split()
    require(text(AC) == "1" and fan == "auto" and access == "rw"
            and mode in LIMITS and text(node / "xmg_curve") == "idle", "AC or fan mode changed")
    limits = tuple(int(text(RAPL / f"constraint_{i}_power_limit_uw")) for i in (0, 1))
    require(limits == tuple(n * 1_000_000 for n in LIMITS[mode]), "unsettled CPU limits")
    return mode


def linux():
    return sp.check_output(["powerprofilesctl", "get"], text=True, timeout=4).strip()


def cpu_counters():
    # Keep only CPU ticks and per-core clocks for offline policy replay.
    counters = {}
    for line in text(Path("/proc/stat")).splitlines():
        if not line.startswith("cpu"):
            break
        name, *ticks = line.split()
        counters[name] = [int(x) for x in ticks[:8]]
        require(len(counters[name]) == 8, "truncated CPU ticks")
    clocks = {}
    for name in counters.keys() - {"cpu"}:
        root = CPU.parent / name / "cpufreq"
        clocks[name] = [int(text(root / field)) for field in ("scaling_cur_freq", "scaling_max_freq")]
    require("cpu" in counters and clocks, "no CPU samples")
    return counters, clocks


def data(temp):
    stamp = time.monotonic_ns()
    record = dict(time=stamp, energy=int(text(RAPL / "energy_uj")),
                  cpu_c=int(text(temp)) / 1000,
                  throttle_ms=int(text(CPU / "thermal_throttle/package_throttle_total_time_ms")),
                  max_khz=int(text(CPU / "cpufreq/scaling_max_freq")))
    record["cpu_ticks"], record["clocks"] = cpu_counters()
    record["energy_range"] = int(text(RAPL / "max_energy_range_uj"))
    result = sp.check_output(["nvidia-smi", "--id=0000:01:00.0",
                              "--query-gpu=utilization.gpu,power.draw,enforced.power.limit,clocks.gr,temperature.gpu",
                              "--format=csv,noheader,nounits"], text=True, timeout=3)
    gpu = [float(k) for k in result.strip().split(",")]
    require(len(gpu) == 5 and all(math.isfinite(x) for x in gpu), "invalid GPU data")
    record.update(zip(("gpu_pct", "gpu_w", "gpu_limit_w", "gpu_mhz", "gpu_c"), gpu))
    return record


def summary(durations):
    require(len(durations) >= 100 and all(math.isfinite(x) and x > 0 for x in durations),
            "invalid frame times")
    ms = sorted(durations)
    worst = math.ceil(len(ms) / 100)
    return dict(fps=1000/statistics.mean(ms), low1=1000/statistics.mean(ms[-worst:]),
                p99_ms=ms[math.ceil(.99*len(ms))-1], frames=len(ms), duration=sum(ms)/1000)


def cpu_watts(first, last):
    period = (last["time"] - first["time"]) / 1e9
    limit = first["energy_range"]
    require(limit == last["energy_range"] and 0 < period * 300e6 < limit / 2,
            "ambiguous energy or time interval")
    require(all(0 <= row["energy"] < limit for row in (first, last)), "invalid CPU energy")
    watts = ((last["energy"] - first["energy"]) % limit) / (period * 1e6)
    require(0 <= watts <= 300, "CPU energy counter reset")
    return watts


def run(exe, out, scene, frames, expected, system):
    require(scene in ("gpu", "mixed") and 100 <= frames <= 6000, "invalid scene or frames")
    require(profile() == expected and linux() == system, "initial profile mismatch")
    temp, = [h / "temp1_input" for h in Path("/sys/class/hwmon").glob("hwmon*")
             if text(h / "name") == "coretemp"]
    before = data(temp)
    require(before["cpu_c"] < 88 and before["gpu_c"] < 80, "wait for cooling")
    out.mkdir()
    obs = []
    with (out / "frames_ms.txt").open("x") as f, (out / "renderer.log").open("x") as log:
        proc = sp.Popen([str(exe.resolve()), scene, str(frames)], stdout=f, stderr=log,
                        env=dict(os.environ, OMP_WAIT_POLICY="PASSIVE"))
        try:
            start = time.monotonic()
            while proc.poll() is None:
                t = time.monotonic()
                require(t-start < 65 and text(AC) == "1", "timeout or AC disconnected")
                sample = data(temp)
                obs.append(sample)
                require(sample["max_khz"] == before["max_khz"], "CPU turbo limit changed")
                require(sample["gpu_c"] < 86 and sample["cpu_c"] < 101, "end benchmark, hot device")
                if len(obs) % 4 == 1:
                    require(profile() == expected and linux() == system, "profile changed")
                time.sleep(max(.01, t + .5 - time.monotonic()))
            require(proc.returncode == 0, "render failed")
        finally:
            if proc.poll() is None:
                proc.kill()
                proc.wait()
            (out / "samples.json").write_text(json.dumps(obs, indent=2))
    require(profile() == expected and linux() == system, "profile mismatch after render")
    renderer, a, b = (out / "renderer.log").read_text().splitlines()
    begin, finish = int(a.split()[1]), int(b.split()[1])
    require(a.startswith("START ") and b.startswith("END ") and "RTX 2070" in renderer, "bad renderer")
    timings = list(map(float, (out / "frames_ms.txt").read_text().splitlines()))
    stats = summary(timings)
    require(len(timings) == frames and abs((finish-begin)/1e9 - stats["duration"]) < .001,
            "frame count or elapsed time mismatch")
    samples = [s for s in obs if begin <= s["time"] <= finish]
    require(len(samples) >= 5, "not enough measured samples")
    first, last = samples[0], samples[-1]
    require(all(a["time"] < b["time"] and a["throttle_ms"] <= b["throttle_ms"]
                for a, b in zip(samples, samples[1:])), "clock or throttle counter reset")
    stats.update(scene=scene, mode=expected, linux=system, renderer=renderer,
                 max_khz=first["max_khz"], pixels=b.split()[3], physics=b.split()[5],
                 cpu_w=cpu_watts(first, last),
                 throttle_ms=last["throttle_ms"]-first["throttle_ms"], samples=len(samples),
                 start_cpu=before["cpu_c"], start_gpu=before["gpu_c"])
    for key in ["gpu_pct", "gpu_w", "gpu_limit_w", "gpu_mhz", "gpu_c", "cpu_c"]:
        stats[key] = statistics.median(s[key] for s in samples)
    (out / "result.json").write_text(json.dumps(stats, indent=2) + "\n")
    return stats


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("scene", choices=["gpu", "mixed"])
    parser.add_argument("output", type=Path)
    parser.add_argument("--long", action="store_true", help="4800 GPU or 1800 mixed frames")
    parser.add_argument("--render", type=Path, default=Path("./render"))
    args = parser.parse_args()
    frames = (4800 if args.long else 1500) if args.scene == "gpu" else (1800 if args.long else 720)
    print(json.dumps(run(args.render, args.output, args.scene, frames, profile(), linux()), indent=2))

