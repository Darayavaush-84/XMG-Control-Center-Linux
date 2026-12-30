# XMG NEO 15 (E20) benchmarks

These tools compare fixed hardware profiles on one laptop. The app does not run them. The automated test suite uses synthetic inputs. Running the renderer is a separate, deliberate load test.

## Results

Median frames per second across three runs per mode and scene on 29 December 2026. Each run excludes 240 warm-up frames.

| Series | Workload | Balanced | Enthusiast | Overboost |
| --- | --- | ---: | ---: | ---: |
| Short | GPU rendering | 176.53 | 195.71 | 195.35 |
| Short | Rendering + CPU simulation | 71.02 | 73.48 | 76.21 |
| Long | GPU rendering | 176.40 | 197.54 | 197.46 |
| Long | Rendering + CPU simulation | 59.09 | 65.57 | 68.20 |

In the long graphics scene, Enthusiast and Overboost both reached a median GPU clock of 1,515 MHz under a 115 W GPU limit. Their 0.08 fps difference was smaller than the variation between runs. In the long mixed scene, the median frame rate for Overboost was about 4% higher than for Enthusiast.

These measurements compare **fixed modes**. The mixed scene stayed below the default CPU threshold for Overboost. Select it manually to measure that workload. A specific game's performance needs testing in that game.

## Test conditions

* XMG NEO 15 (E20), Intel Core i7-10875H, 16 logical processors, RTX 2070 SUPER Mobile, NVIDIA 620.85.02.
* Control Center 0.6.0 and kernel module 0.3.0. Linux Performance profile, 4,500 MHz CPU ceiling, AC power and automatic fans. The desktop session stayed active.
* Offscreen EGL and OpenGL ES 3.2 at 1920 × 1080 with four shader samples per pixel and a wait for each frame to finish. The mixed scene adds a six-thread numerical simulation before each frame.
* Short runs measure 1,500 GPU frames or 720 mixed frames. Long runs measure 4,800 or 1,800 respectively. Compare profiles within the same series because the run length changes how much of the animation is measured.

## Reproduce the comparison

The scripts expect the test laptop's NVIDIA GPU at `0000:01:00.0`, the XMG driver, Linux powercap counters and readable CPU energy and throttle counters. You need G++, OpenMP, EGL, OpenGL ES 3, `nvidia-smi`, `powerprofilesctl` and Python 3.

Record your settings first. Temporarily turn off workload switching and XMG sync if enabled. Keep the Linux profile, CPU ceiling, AC power and automatic cooling fixed. The scripts read the selected mode and stop if a check detects a change. They never select a mode for you. The temperature and time cutoffs apply only to the benchmark.

From the repository root, build the renderer and create a fresh results directory.

```bash
work=$(mktemp -d)
mkdir "$work/long"
g++ -std=c++17 -O3 -Wall -Wextra -Werror -fopenmp benchmarks/render.cpp -lEGL -lGLESv2 -o "$work/render"
```

Select Balanced first. Run each command separately and allow the laptop to cool between runs.

```bash
python3 -B benchmarks/measure.py gpu "$work/long/1-balanced-gpu" --render "$work/render" --long
python3 -B benchmarks/measure.py mixed "$work/long/1-balanced-mixed" --render "$work/render" --long
```

Repeat with Enthusiast and Overboost, changing the directory names to match. Use a new directory for every run. Rotate the order of the modes across repetitions. For a short series, omit `--long` and use a separate parent directory. Restore your original settings when finished.

Calculate medians once every mode has the same number of completed runs for each scene.

```bash
python3 -B benchmarks/summarize.py "$work/long"
```

The summary checks every run against the recorded frame times. FPS is the frame count divided by total duration. The 1% low is 1,000 divided by the mean duration in milliseconds of the slowest 1% of frames, rounding the frame count up. The 99th percentile is a frame time.

Power and clock measurements are sampled roughly every half second. CPU package power comes from the RAPL energy difference. GPU power is the median of the readings. Throttle time is the change in the package counter over a run, so duration matters.

## Explore fan thresholds without hardware access

`fan_plan.py` reads the same reference tables checked by the Rust tests. This example creates two hypothetical channels, each with its own CPU and GPU curves. Edit the plan to try different thresholds.

```bash
plan_dir=$(mktemp -d)
python3 -B benchmarks/fan_plan.py --example 5B9F > "$plan_dir/plan.json"
printf '[[48,35],[53,35],[56,35],[53,35],[49,35]]\n' > "$plan_dir/trace.json"
python3 -B benchmarks/fan_plan.py --plan "$plan_dir/plan.json" --trace "$plan_dir/trace.json"
```

Each pair of integer temperatures represents one evaluation. The step increases only above `up` and decreases only below `down`. It moves at most one step per evaluation. Step zero is implicit. Each channel uses the higher of its CPU and GPU requests, with `levels` expressed on the editor's scale.

Starting at rest, the comparison explores reachable states within the temporary trial's allowed range. For each input it keeps a shortest history reaching the firmware state and the two hypothetical channel states. A conflict returns the first example that demonstrates it. Try setting the second CPU level to 45 on just the second channel or the second CPU down threshold to 48 on both.

| `compatible` | Interpretation |
| --- | --- |
| `true` | Five shared values can represent the common request. |
| `false` | A conflict prevents a shared representation. |
| `null` | The analysis did not reach a step. |

The firmware still controls fan startup, ramping, differences between outputs and stopping. This tool sends no controller requests and writes no configuration. Its output cannot predict actual RPM, noise or thermal performance.
