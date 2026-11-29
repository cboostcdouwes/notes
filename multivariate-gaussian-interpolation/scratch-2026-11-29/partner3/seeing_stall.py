"""K6f-03 seed 1: why seeing stalled at 0.67 from 1,314 to 6,902 steps (layout-03, --model-fourier 64).

Cells: the maze's free cells of one step length (`env.cell`). Seen by 1,314: cells any kept position was in.
Frontier: seen cells with an unseen free neighbour. For the stored step model at 1,314, 2,284 and 3,970: from the
frontier cells' centres, the actions toward each unseen neighbour that truly move at least 0.9 step; the share the
model predicts under 0.7 step (a wall the model sees and the maze has not). Also where the agent spent its steps and
which goals it commanded itself (`goal` of the experience), by distance to the nearest unseen cell."""
import os
import sys
from pathlib import Path

import jax
import jax.numpy as jnp
import numpy as np

from gcrl import runs, step_model
from gcrl.checks import config_of
from gcrl.training import environment_of
from gcrl_maze import env as maze_env

MEMBER = int(os.environ.get("MEMBER", "0"))
ROOT = Path("/home/cboost/Cboost/Experiments/multivariate-gaussian-interpolation")
RUN = sys.argv[1] if len(sys.argv) > 1 else "20261129-002622-model-fourier-03-now-s1"
SEEN_AT = int(sys.argv[2]) if len(sys.argv) > 2 else 1314
record = next(found for found in runs.records(ROOT) if found["id"] == runs.known(ROOT, RUN))
config = config_of(record)
env = environment_of(record["layout"], config)
L = float(env.step_scale)
found = runs.experience(ROOT, RUN)
position, goal = found["position"][MEMBER, :, 0], found["goal"][MEMBER, :, 0]
cell_of = jax.jit(jax.vmap(lambda p: env.observed_cell(p)))
cells = np.asarray(cell_of(jnp.asarray(position)))
seen = np.zeros(env.cells, bool)
seen[cells[:SEEN_AT][cells[:SEEN_AT] >= 0]] = True
seen_end = np.zeros(env.cells, bool)
seen_end[cells[cells >= 0]] = True
print(f"{RUN}: cells {env.cells}, seen by {SEEN_AT} {seen.mean():.2f}, by the end {seen_end.mean():.2f}")

# cell centres
side = int(np.ceil(float(env.observation_high[0]) / L))
grid = np.array([[(i + 0.5) * L, (j + 0.5) * L] for i in range(side) for j in range(side)])
index = np.asarray(cell_of(jnp.asarray(grid)))
centre = {int(c): grid[k] for k, c in enumerate(index) if c >= 0}
unseen_centres = np.array([centre[c] for c in centre if not seen[c]])
pairs = []
for c, p in centre.items():
    if not seen[c]:
        continue
    for d in ((1, 0), (-1, 0), (0, 1), (0, -1)):
        q = p + L * np.array(d)
        qc = int(np.asarray(cell_of(jnp.asarray(q[None])))[0])
        if qc >= 0 and not seen[qc]:
            pairs.append((p, np.array(d, float)))
starts = jnp.asarray(np.array([p for p, _ in pairs]))
acts = jnp.asarray(np.array([d for _, d in pairs]))
truth = np.asarray(jax.vmap(env.true_step)(starts, acts))
opens = np.linalg.norm(truth - np.asarray(starts), axis=-1) / L >= 0.9
print(f"frontier moves into unseen cells: {len(pairs)}, open {opens.sum()}")
folder = runs.tier_folder(ROOT, "large", runs.with_outputs(ROOT, record)) / "networks"
after = step_model.after(config, env)
for at in (1314, 2284, 3970):
    if not (folder / f"{at:07d}.npz").exists():
        continue
    with np.load(folder / f"{at:07d}.npz") as arrays:
        stored = runs.networks_from(dict(arrays))
    model = [(jnp.asarray(w[MEMBER]), jnp.asarray(b[MEMBER])) for w, b in stored["model"]]
    guess = np.asarray(jax.vmap(lambda s, a: after(model, s, a))(starts, acts))
    short = np.linalg.norm(guess - np.asarray(starts), axis=-1) / L < 0.7
    print(f"  model at {at}: open frontier moves predicted under 0.7 step {short[opens].mean():.2f}")

near_unseen = lambda points: np.min(np.linalg.norm(points[:, None] - unseen_centres[None], axis=-1), axis=1)
for lo, hi in ((SEEN_AT, 2284), (2284, 3970), (3970, 6902)):
    where = near_unseen(position[lo:hi:5])
    goals = near_unseen(goal[lo:hi:5])
    print(f"steps {lo}-{hi}: positions within one unit of an unseen cell {np.mean(where < 1):.2f}; commanded goals "
          f"within one unit {np.mean(goals < 1):.2f}, median distance {np.median(goals):.1f}")
