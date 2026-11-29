"""D: how often layout-03 runs fall into the goal-behind-a-wall trap. For every stored layout-03 run (each member):
the share of steps from 1,000 on whose commanded goal is the most commanded one, that goal, the steps it was
commanded, and the step 95 % of F is first seen (from the record)."""
from pathlib import Path

import numpy as np

from gcrl import runs

ROOT = Path("/home/cboost/Cboost/Experiments/multivariate-gaussian-interpolation")
import sys
CHOSEN = set(sys.argv[1:])
for record in runs.records(ROOT):
    if CHOSEN and record["id"] not in CHOSEN:
        continue
    if record.get("layout") != "layout-03" or record.get("kind") not in (None, "training"):
        continue
    try:
        found = runs.experience(ROOT, record["id"])
    except Exception:
        continue
    goals = found.get("goal")
    if goals is None:
        continue
    for member in range(goals.shape[0]):
        g = goals[member, 1000:12000, 0]
        if len(g) < 3000:
            continue
        sample = g[::25]
        near = np.linalg.norm(sample[:, None] - sample[None], axis=-1) <= 0.75
        top = int(np.argmax(near.sum(1)))
        share = near[top].mean()
        print(f"{share:.2f} {record['id']} member {member}: goals within 0.75 of ({sample[top][0]:.1f}, "
              f"{sample[top][1]:.1f}) for {share:.2f} of steps 1,000 to {len(g) + 1000}")
