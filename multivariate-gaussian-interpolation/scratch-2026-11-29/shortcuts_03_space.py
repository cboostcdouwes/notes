"""Addendum to shortcuts_03.py: from its saved matrices, the learned time of pairs with a wall in the way (true >= 2
times the straight line and >= 5 steps) against pairs in sight (true within 1.01 of the straight line), by distance in
space. Plain numpy on the scratchpad's shortcuts_<RUN>.npz."""
import sys
import numpy as np
PAD = "/tmp/claude-1000/-home-cboost-Cboost-Experiments-multivariate-gaussian-interpolation/3c9e531c-dc66-46fb-b52c-1b8789274cda/scratchpad"
for run in sys.argv[1:]:
    data = np.load(f"{PAD}/shortcuts_{run}.npz")
    points, D, T = data["points"], data["D"], data["T"]
    E = np.linalg.norm(points[:, None] - points[None], axis=-1) / 0.5
    off = ~np.eye(len(points), dtype=bool)
    sight, wall = off & (T <= 1.01 * E), off & (T >= 2 * E) & (T >= 5)
    print(f"{run}: in sight {sight.sum()}, wall in the way {wall.sum()}")
    print("  space (steps)   in sight: learned median (true)      wall: learned median, true median, learned/true")
    for low, high in ((2, 3), (3, 4), (4, 6), (6, 10), (10, 15), (15, 25)):
        a, b = sight & (E >= low) & (E < high), wall & (E >= low) & (E < high)
        line = f"  {low:2d}-{high:2d}          "
        line += f"{np.median(D[a]):6.2f} ({np.median(T[a]):5.1f})  n={a.sum():5d}" if a.any() else " " * 24
        if b.any():
            line += f"      {np.median(D[b]):6.2f}  {np.median(T[b]):6.1f}  {np.median(D[b] / T[b]):5.2f}  n={b.sum()}"
        print(line)
