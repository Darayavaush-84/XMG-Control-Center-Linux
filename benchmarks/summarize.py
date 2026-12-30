"""Verify frame data and compute per-scene medians, retaining all trials."""
import argparse
import csv
import json
from pathlib import Path
from statistics import median
import sys
import measure


def collect(directory):
    result = []
    for folder in sorted(p for p in directory.iterdir() if p.is_dir()):
        path = folder / "result.json"
        measure.require(path.is_file(), f"{folder}: incomplete run")
        row = json.loads(path.read_text())
        record = measure.summary(list(map(float, (path.parent/"frames_ms.txt").read_text().splitlines())))
        for key in record:
            measure.require(record[key] == row[key], f"{path}: inconsistent {key}")
        row["run"] = path.parent.name
        result.append(row)
    measure.require(result, "no complete results")
    return result


def compare(rows):
    measure.require(rows and all(r["mode"] in measure.LIMITS and r["scene"] in {"gpu", "mixed"}
                                 for r in rows), "unknown scene or profile")
    for scene in sorted({r["scene"] for r in rows}):
        batch = [r for r in rows if r["scene"] == scene]
        for key in ("renderer", "linux", "max_khz", "frames", "pixels", "physics"):
            measure.require(len({r[key] for r in batch}) == 1, f"incompatible {key}")
        groups = [[r for r in batch if r["mode"] == mode] for mode in measure.LIMITS]
        measure.require(len({len(g) for g in groups}) == 1 and len(groups[0]) > 0, "uneven profile counts")
        for group in groups:
            fps = [r["fps"] for r in group]
            stats = {k:round(median(r[k] for r in group),2) for k in [
                "fps", "low1", "p99_ms", "gpu_w", "gpu_mhz", "gpu_pct",
                "gpu_limit_w", "cpu_w", "cpu_c", "gpu_c", "throttle_ms"]}
            yield dict(scene=scene, mode=group[0]["mode"], n=len(group),
                       min_fps=round(min(fps),2), max_fps=round(max(fps),2), **stats)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    results = list(compare(collect(parser.parse_args().directory)))
    w = csv.DictWriter(sys.stdout, fieldnames=list(results[0]), lineterminator="\n")
    w.writeheader()
    w.writerows(results)
