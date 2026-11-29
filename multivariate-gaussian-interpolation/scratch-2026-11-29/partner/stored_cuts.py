"""Card L8: does a run's stored graph (built with --edge-cleanup) still hold the edges across walls? For the true list
(learned within the radius, true over learned + 3) and for the edges the stream contradicts (positions within a full
step, passages over learned x 2 + 3), how many the stored paths still give at about their learned time (an edge kept)."""
import sys
from pathlib import Path

import jax
import jax.numpy as jnp
import numpy as np

from gcrl import graph, runs, time_to_goal
from gcrl.checks import config_of
from gcrl.training import environment_of

ROOT = Path("/home/cboost/Cboost/Experiments/multivariate-gaussian-interpolation")
RUN, AT, MEMBER = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
record = next(r for r in runs.records(ROOT) if r["id"] == RUN)
config = config_of(record)
environment = environment_of(record["layout"], config)
folder = runs.tier_folder(ROOT, "large", runs.with_outputs(ROOT, record)) / "networks"
with np.load(folder / f"{AT:07d}.npz") as arrays:
    stored = runs.networks_from(dict(arrays))
nets = {k: [(jnp.asarray(w[MEMBER]), jnp.asarray(b[MEMBER])) for w, b in layers] for k, layers in stored.items()}
built, scale = graph.from_networks(nets)
scale = float(scale)
emb = jax.vmap(lambda o: time_to_goal.distance(config, environment).embedding(nets["time_to_goal"], o))
marks = emb(built.landmarks)
between = np.asarray(jax.lax.map(lambda row: jax.vmap(lambda m: time_to_goal.between(row, m))(marks), marks,
                                 batch_size=8))
true = np.asarray(jax.lax.map(lambda a: jax.vmap(lambda b: environment.true_steps(a[None], b)[0])(built.landmarks),
                              built.landmarks, batch_size=8))
paths = np.asarray(built.paths)
edge = (between <= graph.RADIUS * scale) & ~np.eye(len(true), dtype=bool)
worm = edge & (true > between / scale + 3)
kept = paths <= between * 1.02 + 1e-4
pos = runs.experience(ROOT, RUN)["position"][MEMBER, :AT, 0]
L = np.asarray(built.landmarks)
near = [np.flatnonzero(np.linalg.norm(pos[:, :2] - l[:2], axis=1) <= environment.step_scale) for l in L]
observed = np.full(between.shape, np.inf)
for a, b in zip(*np.nonzero(edge)):
    i, j = near[a], near[b]
    if len(i) and len(j):
        k = np.searchsorted(j, i, side="right"); ok = k < len(j)
        if ok.any():
            observed[a, b] = np.min(j[k[ok]] - i[ok])
contra = edge & np.isfinite(observed) & (observed > between / scale * 2 + 3)
print(f"{RUN} member {MEMBER} at {AT}: scale {scale:.2f}; edges {edge.sum()} (kept in the stored paths {(edge & kept).sum()}); "
      f"across walls {worm.sum()}, kept {(worm & kept).sum()}; contradicted by the stream {contra.sum()}, kept "
      f"{(contra & kept).sum()}, of them across walls {(contra & kept & worm).sum()}")
