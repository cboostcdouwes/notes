"""Card T4: the cell graph's size per run (cells, walked edges, out-degree), for the budget line of its finding."""
import sys

import numpy as np

from gcrl import runs

root = runs.repository(runs.working_tree())
for run in sys.argv[1:]:
    p = runs.experience(root, run)["position"][0, :, 0]
    for size in (0.25, 0.125):
        keys = np.floor(p[:, :2] / size).astype(np.int64)
        _, cell = np.unique(keys, axis=0, return_inverse=True)
        cell = cell.ravel()
        edges = np.unique(np.stack([cell[:-1], cell[1:]], 1)[cell[:-1] != cell[1:]], axis=0)
        degree = np.bincount(edges[:, 0], minlength=cell.max() + 1)
        print(f"{run} cell {size}: {len(p)} steps, {cell.max() + 1} cells, {len(edges)} walked edges, "
              f"out-degree max {degree.max()}, cells with more than 11 successors {np.sum(degree > 11)}")
