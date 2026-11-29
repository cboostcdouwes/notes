"""Headwind: in each stretch of steps, the corridor steps' action sectors (8, east first) and the y they reach."""
import sys
import numpy as np
from gcrl import runs
seen = runs.experience(runs.repository(runs.working_tree()), sys.argv[1])
pos = seen["position"][0, :, 0, :2].astype(np.float64)
act = seen["action"][0, :, 0, :2].astype(np.float64)
sector = (np.mod(np.arctan2(act[:, 1], act[:, 0]), 2 * np.pi) / (np.pi / 4)).astype(int) % 8
for a, b in [(0, 250), (250, 750), (750, 1300), (1300, 2000), (2000, 3000)]:
    inside = np.flatnonzero(pos[a:b, 0] > 6.2) + a
    counts = np.bincount(sector[inside], minlength=8)
    print(f"{a}-{b}: corridor steps {len(inside)}, sectors {counts.tolist()}, highest y {pos[inside + 1, 1].max() if len(inside) else 0:.2f}, "
          f"x of the starts {np.percentile(pos[inside, 0], [10, 50, 90]).round(1).tolist() if len(inside) else []}")
