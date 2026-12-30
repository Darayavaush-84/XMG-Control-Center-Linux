"""Offline E20 Balanced fan requests. No hardware I/O and no RPM prediction."""
import argparse
from collections import deque
from dataclasses import dataclass
import json
from pathlib import Path
import sys


def load_tables():
    # This JSON literal is checked against the Rust firmware tables by cargo test.
    data = (Path(__file__).resolve().parents[1] / "tests/tables.js").read_text()
    prefix = "const fixtureTables = "
    if not data.startswith(prefix):
        raise ValueError("unexpected fixture format")
    return json.loads(data[len(prefix):].strip().removesuffix(";"))


TABLES = load_tables()
FAMILIES = TABLES["families"]
SENSORS = ("cpu", "gpu")
FLOORS = TABLES["presets"]["Silent"]
TOP = TABLES["top"]


def require(test, message):
    if not test:
        raise ValueError(message)


def keys(obj, names):
    require(type(obj) is dict and obj.keys() == set(names), f"expected keys {names}")


def sequence(values, size, maximum):
    require(type(values) is list and len(values) == size
            and all(type(v) is int and 1 <= v <= maximum for v in values)
            and values == sorted(values), f"expected {size} ordered values in 1..{maximum}")
    return tuple(values)


@dataclass(frozen=True)
class Axis:
    up: tuple
    down: tuple
    levels: tuple

    @classmethod
    def parse(cls, raw, size):
        keys(raw, ("up", "down", "levels"))
        up = sequence(raw["up"], size, 125)
        down = sequence(raw["down"], size, 125)
        # With integral sensors and strict tests, down == up + 1 gives
        # adjacent, non-overlapping switch points (zero hysteresis).
        require(all(d <= u + 1 for d, u in zip(down, up)), "overlapping thresholds")
        require(all(down[i] <= up[i+1] for i in range(size-1)), "ambiguous step")
        return cls(up, down, (0,) + sequence(raw["levels"], size, TOP))

    def advance(self, step, temperature):
        """One firmware invocation. Equal thresholds leave the step unchanged."""
        if step < len(self.up) and temperature > self.up[step]:
            return step + 1
        if step > 0 and temperature < self.down[step-1]:
            return step - 1
        return step


def example(family="5B9F"):
    targets = []
    for _ in range(2):
        target = {}
        for sensor, table in zip(SENSORS, FAMILIES[family]["Balanced"]):
            target[sensor] = {
                "up": list(table["up"]), "down": list(table["down"]),
                "levels": list(TABLES["presets"]["Enhanced"]) +
                          [n // 2 for n in table["levels"][6:]],
            }
        targets.append(target)
    return {"family": family, "fans": targets}


def axes(plan):
    keys(plan, ("family", "fans"))
    family = plan["family"]
    require(type(family) is str and family in FAMILIES, "unknown family")
    require(type(plan["fans"]) is list and len(plan["fans"]) == 2, "expected two fans")
    for item in plan["fans"]:
        keys(item, SENSORS)
    for sensor, table in zip(SENSORS, FAMILIES[family]["Balanced"]):
        factory = Axis(tuple(table["up"]), tuple(table["down"]),
                       tuple(n // 2 for n in table["levels"]))
        first, second = (Axis.parse(fan[sensor], len(factory.up)) for fan in plan["fans"])
        yield sensor, table["stop"], (factory, first, second)


def reachable(stop, channels):
    """Shortest temperature history for each reachable triple, starting at rest."""
    initial = (0, 0, 0)
    queue = deque([(initial, ())])
    visited = {initial}
    while queue:
        steps, trace = queue.popleft()
        yield steps, trace
        for temp in range(1, stop):
            next_steps = tuple(channel.advance(step, temp)
                               for channel, step in zip(channels, steps))
            if next_steps not in visited:
                visited.add(next_steps)
                queue.append((next_steps, trace + (temp,)))


def analyze(plan):
    """Check equivalence of *requests* before ramp, coast, fan gating or spin-up.

    Each sensor can be excited alone while the other stays at step zero.
    Equality on both single-sensor state graphs is also sufficient for
    equality after their maximum. It says nothing about physical fan speed.
    """
    domains = list(axes(plan))
    seen = {}
    counts = {}
    for sensor, stop, channels in domains:
        factory, first, second = channels
        counts[sensor] = 0
        for (k, i, j), trace in reachable(stop, channels):
            counts[sensor] += 1
            a, b = first.levels[i], second.levels[j]
            witness = dict(sensor=sensor, inputs=list(trace), step=k, requests=[a, b])
            if a != b:
                return dict(compatible=False, reason="different_requests", witness=witness)
            if k == 0 or k > 5:
                if a != factory.levels[k]:
                    return dict(compatible=False, reason="fixed_step", witness=witness)
            elif k in seen and seen[k]["requests"][0] != a:
                return dict(compatible=False, reason="shared_step",
                            witness=witness, previous=seen[k])
            else:
                seen.setdefault(k, witness)
    points = []
    for i, floor in enumerate(FLOORS, 1):
        minimum = max(floor, points[-1] if points else 0)
        if i not in seen:
            # A step above the admitted band is unobserved, never free evidence.
            return dict(compatible=None, reason="unobserved_step", step=i)
        value = seen[i]["requests"][0]
        if not minimum <= value <= TOP:
            return dict(compatible=False, reason="out_of_range", minimum=minimum, witness=seen[i])
        points.append(value)
    return dict(compatible=True, common_points=points, states=counts)


def preview(plan, temperatures):
    """Requested values for two hypothetical channels. One sample per EC tick."""
    inputs = list(axes(plan))
    state = [(0, 0, 0), (0, 0, 0)]
    for pair in temperatures:
        require(type(pair) in (tuple, list) and len(pair) == 2, "expected CPU and GPU samples")
        targets = [0, 0]
        for n, (temp, (_, stop, channels)) in enumerate(zip(pair, inputs)):
            require(type(temp) is int and 1 <= temp < stop, "sample outside trial range")
            state[n] = tuple(ch.advance(idx, temp) for ch, idx in zip(channels, state[n]))
            for fan in range(2):
                targets[fan] = max(targets[fan], channels[fan+1].levels[state[n][fan+1]])
        yield {"temperatures": pair, "requests": targets, "factory_steps": [s[0] for s in state]}


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    source = cli.add_mutually_exclusive_group(required=True)
    source.add_argument("--example", choices=FAMILIES)
    source.add_argument("--plan", type=Path)
    cli.add_argument("--trace", type=Path, help="JSON array of integer [CPU, GPU] pairs")
    args = cli.parse_args()
    try:
        if args.example:
            require(not args.trace, "--trace requires --plan")
            print(json.dumps(example(args.example), indent=2))
        else:
            profile = json.loads(args.plan.read_text())
            result = analyze(profile)
            if args.trace:
                result["preview"] = list(preview(profile, json.loads(args.trace.read_text())))
            print(json.dumps(result, indent=2))
    except (OSError, ValueError) as err:
        sys.exit(str(err))
