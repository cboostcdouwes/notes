"""Headwind: the deepest x reached by each step, and how the steps between frontier gains are spent."""
import sys
import numpy as np
from gcrl import runs
run = sys.argv[1]
seen = runs.experience(runs.repository(runs.working_tree()), run)
pos = seen["position"][0, :, 0, :2].astype(np.float64)
deep = np.maximum.accumulate(pos[:, 0])
for t in [250, 500, 750, 1000, 1500, 2000, 2500, 3000, 4000, 6000]:
    if t < len(pos):
        inside = pos[:t, 0] > 6
        print(t, "deepest x", deep[t].round(2), "share of steps in corridor so far", inside.mean().round(3))
gains = np.flatnonzero(np.diff(deep) > 0)
print("steps that pushed the frontier past 6:", (deep[gains + 1] > 6).sum(), "first at", gains[deep[gains + 1] > 6][:1])
from gcrl.headwind import free_cells
index = free_cells(0.5)
cells = np.floor(pos / 0.5).astype(int)
ids = index[np.clip(cells[:, 0], 0, 23), np.clip(cells[:, 1], 0, 23)]
room = {i for i in np.unique(index[:12, :12]) if i >= 0}
corr = {i for i in np.unique(index[12:, :]) if i >= 0}
for t in [250, 750, 1314, 2284, 3970]:
    s = set(ids[:t][ids[:t] >= 0].tolist())
    missing = [tuple(np.argwhere(index == i)[0]) for i in (room | corr) - s]
    print(t, "room seen", len(s & room), "/", len(room), "corridor", len(s & corr), "/", len(corr), "missing", missing[:12])
