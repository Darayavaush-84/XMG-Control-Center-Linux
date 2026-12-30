"""Independent requests, reachability and hysteresis. No device access."""
import copy
import unittest

import fan_plan as fp


class Planner(unittest.TestCase):
    def test_equal_axes_reduce_to_five_common_points(self):
        for family in ("5B9F", "5BAF"):
            for name in fp.TABLES["presets"]:
                points = fp.TABLES["presets"][name]
                plan = fp.example(family)
                for fan in plan["fans"]:
                    for sensor in fp.SENSORS:
                        fan[sensor]["levels"][:5] = points
                result = fp.analyze(plan)
                self.assertTrue(result["compatible"])
                self.assertEqual(result["common_points"], points)
                self.assertEqual(result["states"], {"cpu": 7, "gpu": 6})
        # T5 cannot normally be reached inside the 5B8F trial band from rest.
        self.assertEqual(fp.analyze(fp.example("5B8F")),
                         dict(compatible=None, reason="unobserved_step", step=5))

    def test_independent_request_has_a_replayable_counterexample(self):
        plan = fp.example()
        plan["fans"][1]["cpu"]["levels"][1] = 45
        refusal = fp.analyze(plan)
        self.assertFalse(refusal["compatible"])
        self.assertEqual(refusal["reason"], "different_requests")
        witness = refusal["witness"]
        self.assertEqual(witness["requests"], [40, 45])
        trace = [[v, 35] for v in witness["inputs"]]
        self.assertEqual(list(fp.preview(plan, trace))[-1]["requests"], witness["requests"])

    def test_rising_and_falling_conflicts_even_when_both_fans_agree(self):
        for key, index, value in [("up", 1, 53), ("down", 1, 48)]:
            plan = fp.example()
            for fan in plan["fans"]:
                fan["cpu"][key][index] = value
            result = fp.analyze(plan)
            self.assertFalse(result["compatible"])
            self.assertEqual(result["reason"], "shared_step")
            a, b = result["previous"], result["witness"]
            self.assertEqual(a["step"], b["step"])
            self.assertNotEqual(a["requests"], b["requests"])
            for witness in [a, b]:
                trace = [[v, 35] for v in witness["inputs"]]
                self.assertEqual(list(fp.preview(plan, trace))[-1]["requests"], witness["requests"])

    def test_both_thermal_inputs_share_the_same_slots(self):
        profile = fp.example()
        for fan in profile["fans"]:
            fan["gpu"]["levels"][2] = 55
        result = fp.analyze(profile)
        self.assertEqual(result["reason"], "shared_step")
        self.assertEqual({result[k]["sensor"] for k in ("witness", "previous")}, set(fp.SENSORS))
        self.assertEqual(result["witness"]["step"], 3)

    def test_dead_band_and_one_step_per_call(self):
        plan = fp.example()
        temperatures = [48, 49, 55, 56, 55, 50, 49, 45, 44, 74, 74, 74, 74, 74, 74]
        rows = list(fp.preview(plan, [(t, 32) for t in temperatures]))
        self.assertEqual([r["factory_steps"][0] for r in rows],
                         [0, 1, 1, 2, 2, 2, 1, 1, 0, 1, 2, 3, 4, 5, 6])
        self.assertEqual([r["requests"][0] for r in rows],
                         [0, 35, 35, 40, 40, 40, 35, 35, 0, 35, 40, 50, 60, 65, 65])
        for pair in [(75, 35), (40, 68), (0, 10), (40, None), (43, True)]:
            with self.assertRaises(ValueError):
                list(fp.preview(plan, [pair]))

    def test_invalid_profiles_are_never_reported_as_compatible(self):
        initial = fp.example()
        for bad in [None, [], {}, {"family": "5B9F", "fans": []},
                    {**initial, "apply": True}, {**initial, "family": "unknown"}]:
            with self.assertRaises(ValueError):
                fp.analyze(bad)
        for key, value in [("levels", [1]), ("up", [1, 2, 3, 4, 5, 6]),
                           ("down", [49, 51, 99, 98, 99, 100]),
                           ("up", [True, 55, 60, 65, 68, 72])]:
            plan = copy.deepcopy(initial)
            plan["fans"][0]["cpu"][key] = value
            with self.assertRaises(ValueError):
                fp.analyze(plan)
        for fan in initial["fans"]:
            fan["cpu"]["levels"][0] = 29
        self.assertEqual(fp.analyze(initial)["reason"], "shared_step")
        for fan in initial["fans"]:
            fan["gpu"]["levels"][0] = 29
        self.assertEqual(fp.analyze(initial)["reason"], "out_of_range")
