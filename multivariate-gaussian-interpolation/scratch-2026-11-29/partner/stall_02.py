"""Card L2f: on layout-02 seeing stalls at 0.39 from step 435 to 756. Per window of 50 steps: the new cells seen, the
spread of positions, how often the commanded goal changed, the mean distance to the goal, and the mean move."""
import sys
from pathlib import Path

import numpy as np

from gcrl import runs

ROOT = Path("/home/cboost/Cboost/Experiments/multivariate-gaussian-interpolation")
RUN = sys.argv[1]
found = runs.experience(ROOT, RUN)
pos, goal, act = found["position"][0, :, 0], found["goal"][0, :, 0], found["action"][0, :, 0]
cells = set()
for start in range(0, int(sys.argv[2]) if len(sys.argv) > 2 else 1500, 50):
    w = slice(start, start + 50)
    new = 0
    for p in pos[w]:
        c = tuple(np.floor(p[:2]).astype(int))
        if c not in cells:
            cells.add(c); new += 1
    changes = np.sum(np.any(np.diff(goal[w], axis=0) != 0, axis=1))
    moved = np.linalg.norm(np.diff(pos[w], axis=0), axis=1)
    print(f"{start:5d}: new cells {new:2d}, spread {pos[w, :2].std(0).mean():.2f}, goal changes {changes:2d}, "
          f"goal distance {np.linalg.norm(goal[w, :2] - pos[w, :2], axis=1).mean():.2f}, mean move {moved.mean():.3f}, "
          f"stopped {np.mean(moved < 0.05):.2f}, centre {pos[w, :2].mean(0).round(1)}")
