"""Headwind: where a run's steps go, by stretch: in the room or the corridor, standing still (moved under a tenth of
a step), the commanded goal in the room, the corridor's first row or its second (y above 3), and how often the goal
changes."""
import sys
import numpy as np
from gcrl import runs
seen = runs.experience(runs.repository(runs.working_tree()), sys.argv[1])
pos = seen["position"][0, :, 0, :2].astype(np.float64)
goal = seen["goal"][0, :, 0, :2].astype(np.float64)
moved = np.r_[np.linalg.norm(np.diff(pos, axis=0), axis=1), 0] / 0.5
changes = np.r_[False, np.any(np.diff(goal, axis=0) != 0, axis=1)]
for a, b in [(0, 250), (250, 750), (750, 1300), (1300, 1700), (1700, 2000), (2000, 2500)]:
    s = slice(a, b)
    g = goal[s]
    print(f"{a}-{b}: in corridor {np.mean(pos[s, 0] > 6):.2f}, still {np.mean(moved[s] < 0.1):.2f}, goals: room "
          f"{np.mean(g[:, 0] <= 6):.2f}, corridor row 1 {np.mean((g[:, 0] > 6) & (g[:, 1] <= 3)):.2f}, row 2 "
          f"{np.mean((g[:, 0] > 6) & (g[:, 1] > 3)):.2f}; new goals {changes[s].sum()}")
still = np.flatnonzero(moved[750:1300] < 0.1) + 750
if len(still):
    act = seen["action"][0, :, 0, :2]
    print("still steps 750-1300:", len(still), "first", still[:5], "last", still[-5:])
    print("  positions (rounded):", np.unique(np.round(pos[still], 1), axis=0)[:10].tolist())
    print("  action length median", np.median(np.linalg.norm(act[still], axis=1)).round(2),
          "goal distance median", np.median(np.linalg.norm(goal[still] - pos[still], axis=1)).round(2))
