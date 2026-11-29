"""Card L2h: where a run's steps go while it sees, between two steps: travelling (more than a step from the commanded
goal, which has not changed in the last step) against near the goal (within a step: arrival and the excursion after it),
and how many cells new to the run each kind finds (`environment.observed_cell`)."""
import sys
from pathlib import Path

import jax
import numpy as np

from gcrl import runs
from gcrl.checks import config_of
from gcrl.training import environment_of

ROOT = Path("/home/cboost/Cboost/Experiments/multivariate-gaussian-interpolation")
RUN, FIRST, LAST = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
record = next(r for r in runs.records(ROOT) if r["id"] == RUN)
config = config_of(record)
environment = environment_of(record["layout"], config)
found = runs.experience(ROOT, RUN)
pos, goal = found["position"][0, :, 0], found["goal"][0, :, 0]
cells = np.asarray(jax.vmap(environment.observed_cell)(pos))
cells = [tuple(np.atleast_1d(c)) for c in cells]
seen, new = set(), np.zeros(len(pos), bool)
for t, c in enumerate(cells):
    new[t] = c not in seen
    seen.add(c)
apart = np.linalg.norm(goal[:, :2] - pos[:, :2], axis=1) / environment.step_scale
window = slice(FIRST, LAST)
far = apart[window] > 1.5
n = new[window]
print(f"{RUN} steps {FIRST}-{LAST}: cells seen by then {len(set(cells[:FIRST]))} -> {len(set(cells[:LAST]))}")
print(f"  travelling (goal over 1.5 steps away): {far.mean():.2f} of the steps, new cells per 100 such steps "
      f"{100 * n[far].mean():.1f}")
print(f"  near the goal: {1 - far.mean():.2f} of the steps, new cells per 100 such steps {100 * n[~far].mean():.1f}")
changes = np.flatnonzero(np.any(np.diff(goal[window], axis=0) != 0, axis=1))
print(f"  goals commanded {len(changes)}, mean steps per goal {(LAST - FIRST) / max(len(changes), 1):.1f}; "
      f"mean distance at command {np.mean(apart[FIRST + changes + 1]):.1f} steps")
