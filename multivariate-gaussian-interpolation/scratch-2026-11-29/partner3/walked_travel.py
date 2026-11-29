"""D: at the trap, what the walked experience says the trapped goal costs. Cells of half a step on the stored
positions up to step T, joined by consecutive kept steps (both ways only where both directions were walked, here
taken undirected for the maze); breadth-first distance in steps from the agent's cell at T to the commanded goal's
cell, against the true time and the learned one (`stall_dip.log`)."""
import os
import sys
from collections import deque
from pathlib import Path

import numpy as np

from gcrl import runs

ROOT = Path("/home/cboost/Cboost/Experiments/multivariate-gaussian-interpolation")
RUN, MEMBER, T = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
found = runs.experience(ROOT, RUN)
p = found["position"][MEMBER, :T, 0]
g = found["goal"][MEMBER, T - 1, 0]
cell = lambda x: tuple(np.floor(x / 0.25).astype(int))
edges = {}
for a, b in zip(p[:-1], p[1:]):
    ca, cb = cell(a), cell(b)
    if ca != cb:
        edges.setdefault(ca, set()).add(cb)
        edges.setdefault(cb, set()).add(ca)
start, goal = cell(p[-1]), cell(g)
seen, queue = {start: 0}, deque([start])
while queue:
    c = queue.popleft()
    for n in edges.get(c, ()):
        if n not in seen:
            seen[n] = seen[c] + 1
            queue.append(n)
near = [d for c, d in seen.items() if max(abs(c[0] - goal[0]), abs(c[1] - goal[1])) <= 1]
print(f"{RUN} member {MEMBER} at {T}: agent {np.round(p[-1], 2)}, goal {np.round(g, 2)}; walked cells {len(edges)}; "
      f"walked hops to the goal's cell {min(near) if near else 'none'} (each hop at most a step)")
