"""Replay and consistency checks. Never start the renderer from a test."""
from copy import deepcopy
import json
import math
from pathlib import Path
import tempfile
import unittest

import measure
import summarize


class FrameTimes(unittest.TestCase):
    def test_long_frames_count_against_average_and_one_percent_low(self):
        row = measure.summary([5.] * 198 + [8., 12.])
        self.assertAlmostEqual(row["fps"], 200000 / 1010)
        self.assertEqual(row["low1"], 100)
        self.assertEqual(row["p99_ms"], 5.)
        self.assertEqual(row["duration"], 1.01)
        self.assertEqual(row["frames"], 200)

    def test_partial_or_malformed_runs_never_count(self):
        for bad in (0, math.nan, math.inf, -1):
            with self.assertRaises(RuntimeError):
                measure.summary([5.] * 99 + [bad])
        with self.assertRaises(RuntimeError):
            measure.summary([5.] * 99)
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work) / "incomplete"
            folder.mkdir()
            (folder / "frames_ms.txt").write_text("6.0\n" * 100)
            (folder / "result.json").write_text(json.dumps(measure.summary([5.] * 100)))
            with self.assertRaises(RuntimeError):
                summarize.collect(Path(work))

    def test_counter_wrap_and_reset(self):
        first = dict(time=0, energy_range=1_000_000_000, energy=995_000_000)
        last = dict(time=1_000_000_000, energy_range=1_000_000_000, energy=30_000_000)
        self.assertEqual(measure.cpu_watts(first, last), 35.)
        for invalid in [dict(energy=900_000_000),dict(energy_range=3),dict(time=0),
                        dict(energy=-1),dict(energy=1_000_000_000),dict(time=2_000_000_000)]:
            with self.assertRaises(RuntimeError):
                measure.cpu_watts(first, {**last, **invalid})

    def test_comparison_rejects_mismatched_images_settings_and_missing_modes(self):
        runs = []
        for mode in measure.LIMITS:
            row = measure.summary([6.] * 120)
            row.update(mode=mode, scene="gpu", renderer="local", linux="performance",
                       max_khz=4500000, pixels="114", physics="0", cpu_w=25., cpu_c=72.,
                       gpu_w=110., gpu_mhz=1485., gpu_c=64., gpu_pct=95., gpu_limit_w=115.,
                       throttle_ms=0)
            runs.append(row)
        self.assertEqual(len(list(summarize.compare(runs))), 3)
        for group in [runs[:-1], [*runs, runs[0]], [*runs, {**runs[1], "mode":"unknown"}]]:
            with self.assertRaises(RuntimeError):
                list(summarize.compare(group))
        for key in ("renderer", "linux", "max_khz", "frames", "pixels", "physics"):
            bad = deepcopy(runs)
            bad[0][key] = "altered"
            with self.assertRaises(RuntimeError):
                list(summarize.compare(bad))
