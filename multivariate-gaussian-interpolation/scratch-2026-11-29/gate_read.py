"""The stage-1 gate's two numbers (PLAN.md, stage 1) from the gate runs (labels gate-NN, gate-noise-NN,
gate-television-NN, gate-headwind) and the explorer's steps in gate_explorer.log. Run from the gate worktree:

    uv run python ~/Cboost/Notes/multivariate-gaussian-interpolation/scratch-2026-11-29/gate_read.py
"""
import re
import statistics
from collections import defaultdict
from pathlib import Path

import numpy as np

from gcrl import checks, runs

HERE = Path(__file__).parent
LAYOUTS = [f"{n:02d}" for n in range(4, 13)]
REACHING_LIMIT = 15 * 551  # PLAN: fifteen times the person's median steps moved there

root = runs.repository(runs.working_tree())
explorer = defaultdict(list)
place = None
for line in (HERE / "gate_explorer.log").read_text().splitlines():
    if line.startswith(("layout", "headwind")):
        place = line.split(",")[0] + ("-ground" if "rung ground" in line else "")
    elif "C >= 0.95" in line:
        explorer[place].append(int(re.search(r"C >= 0.95 at step (\d+)", line).group(1)))


def rows(label):
    found = checks.results(root, [label])
    return found


def seeing(kind):
    """Per layout and seed, the agent's steps to 95 % of F against the explorer's median on that layout."""
    ratios, missing = [], 0
    for n in LAYOUTS:
        label = f"gate-{n}" if kind == "maze" else f"gate-{kind}-{n}"
        reference = statistics.median(explorer[f"layout-{n}"])
        for row in rows(label):
            if row["seeing at"] is None:
                missing += 1
                ratios.append(float("inf"))
            else:
                ratios.append(row["seeing at"] / reference)
    return ratios, missing


for kind in ("maze", "noise", "television"):
    ratios, missing = seeing(kind)
    if ratios:
        print(f"seeing, {kind}: median ratio {statistics.median(ratios):.2f} over {len(ratios)} layout-seeds "
              f"({missing} never at 95 %); pass if <= 3: {statistics.median(ratios) <= 3}")

head = rows("gate-headwind")
if head:
    reference = statistics.median(explorer["headwind-ground"])
    steps = [row["seeing at"] for row in head]
    ratios = [s / reference if s is not None else float("inf") for s in steps]
    print(f"seeing, headwind: steps {steps}, ratio median {statistics.median(ratios):.2f} against the ground "
          f"explorer's {reference:.0f}")

curves = []
for n in LAYOUTS:
    found = [record for record in runs.records(root) if record["label"] == f"gate-{n}" and record["end"]]
    if not found:
        continue
    joined = runs.curves(root, found[-1]["id"])
    curves.append((joined["steps"], np.asarray(joined["curves"]["shortfall_on_record"], dtype=float)))
if curves:
    steps = curves[0][0]
    assert all(c[0] == steps for c in curves), "the gate runs' evaluation steps differ"
    mean = np.mean(np.concatenate([c[1] for c in curves], axis=1), axis=1)  # over layouts and seeds
    crossing = next((s for s, m in zip(steps, mean) if m <= checks.PERSON_LEVEL), None)
    print(f"reaching: {len(curves)} layouts; mean J^record over layouts and seeds first <= {checks.PERSON_LEVEL} at "
          f"{crossing} (limit about {REACHING_LIMIT:,}); pass: {crossing is not None and crossing <= REACHING_LIMIT}")
    for s, m in zip(steps, mean):
        if s in (1219, 1811, 2692, 3970, 5387, 6902, 8300) or s == steps[-1]:
            print(f"  step {s}: mean J^record {m:.4f}")
