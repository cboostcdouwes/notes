"""The stage-1 gate's two numbers (PLAN.md, stage 1) from the gate runs (labels gate-NN, gate-noise-NN,
gate-television-NN, gate-headwind) and the explorer's steps in gate_explorer.log. Run from the gate worktree:

    uv run python ~/Cboost/Notes/multivariate-gaussian-interpolation/scratch-2026-11-29/gate_read.py

The held-out run (layouts 13-20, labels heldout-NN, maze only) is read with
    ... gate_read.py heldout 13 20 heldout_explorer.log
"""
import re
import sys
import statistics
from collections import defaultdict
from pathlib import Path

import numpy as np

from gcrl import checks, runs

HERE = Path(__file__).parent
PREFIX, FIRST, LAST, EXPLORER_LOG = (sys.argv[1:5] if len(sys.argv) > 1 else ("gate", 4, 12, "gate_explorer.log"))
LAYOUTS = [f"{n:02d}" for n in range(int(FIRST), int(LAST) + 1)]
REACHING_LIMIT = 15 * 551  # PLAN: fifteen times the person's median steps moved there

root = runs.repository(runs.working_tree())
explorer = defaultdict(list)
place = None
for line in (HERE / EXPLORER_LOG).read_text().splitlines():
    if line.startswith(("layout", "headwind")):
        place = line.split(",")[0] + ("-ground" if "rung ground" in line else "")
    elif "C >= 0.95" in line:
        found = re.search(r"C >= 0.95 at step (\d+)", line)
        if found:
            explorer[place].append(int(found.group(1)))


def rows(label):
    found = checks.results(root, [label])
    return found


def literal(kind):
    """PLAN's words: the median over layouts and seeds of the agent's steps to 95 % of F against three times the
    explorer's, the explorer's steps taken over the same layouts and seeds."""
    agent, reference = [], []
    for n in LAYOUTS:
        label = f"{PREFIX}-{n}" if kind == "maze" else f"{PREFIX}-{kind}-{n}"
        agent += [row["seeing at"] if row["seeing at"] is not None else float("inf") for row in rows(label)]
        reference += explorer[f"layout-{n}"]
    return (statistics.median(agent), statistics.median(reference)) if agent else None


def seeing(kind):
    """Per layout and seed, the agent's steps to 95 % of F against the explorer's median on that layout."""
    ratios, missing = [], 0
    for n in LAYOUTS:
        label = f"{PREFIX}-{n}" if kind == "maze" else f"{PREFIX}-{kind}-{n}"
        reference = statistics.median(explorer[f"layout-{n}"])
        for row in rows(label):
            if row["seeing at"] is None:
                missing += 1
                ratios.append(float("inf"))
            else:
                ratios.append(row["seeing at"] / reference)
    return ratios, missing


for kind in ("maze", "noise", "television"):
    medians = literal(kind)
    if medians:
        agent, reference = medians
        print(f"seeing, {kind}, literal: agent's median {agent} steps, explorer's {reference}, ratio "
              f"{agent / reference:.2f}; pass if <= 3: {agent / reference <= 3}")
    ratios, missing = seeing(kind)
    if ratios:
        print(f"seeing, {kind}: median ratio {statistics.median(ratios):.2f} over {len(ratios)} layout-seeds "
              f"({missing} never at 95 %); pass if <= 3: {statistics.median(ratios) <= 3}")

head = rows(f"{PREFIX}-headwind")
if head:
    reference = statistics.median(explorer["headwind-ground"])
    steps = [row["seeing at"] for row in head]
    ratios = [s / reference if s is not None else float("inf") for s in steps]
    print(f"seeing, headwind: steps {steps}, ratio median {statistics.median(ratios):.2f} against the ground "
          f"explorer's {reference:.0f}")

curves = []
for n in LAYOUTS:
    found = [record for record in runs.records(root) if record["label"] == f"{PREFIX}-{n}" and record["end"]]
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
