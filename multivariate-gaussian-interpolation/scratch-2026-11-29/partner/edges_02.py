"""Card L2: at the stored graph of a run, how many of its edges (learned time within RADIUS of the scale) cross a wall,
i.e. join landmarks whose true time is far longer than the edge; and how the graph's shortest paths compare with
the true times between landmarks."""
import sys
from pathlib import Path

import jax
import jax.numpy as jnp
import numpy as np

from gcrl import graph, runs, time_to_goal
from gcrl.checks import config_of
from gcrl.training import environment_of

ROOT = Path("/home/cboost/Cboost/Experiments/multivariate-gaussian-interpolation")
RUN = sys.argv[1]
record = next(r for r in runs.records(ROOT) if r["id"] == RUN)
config = config_of(record)
environment = environment_of(record["layout"], config)
folder = runs.tier_folder(ROOT, "large", runs.with_outputs(ROOT, record)) / "networks"
for at in map(int, sys.argv[2:]):
    with np.load(folder / f"{at:07d}.npz") as arrays:
        stored = runs.networks_from(dict(arrays))
    for member in range(next(iter(stored.values()))[0][0].shape[0]):
        nets = {k: [(jnp.asarray(w[member]), jnp.asarray(b[member])) for w, b in layers] for k, layers in stored.items()}
        built, scale = graph.from_networks(nets)
        scale = float(scale)
        emb = jax.vmap(lambda o: time_to_goal.distance(config, environment).embedding(nets["time_to_goal"], o))
        marks = emb(built.landmarks)
        learned = np.asarray(jax.vmap(jax.vmap(time_to_goal.between, (None, 0)), (0, None))(marks, marks)) / scale
        true = np.asarray(jax.vmap(jax.vmap(environment.true_steps, (None, 0)), (0, None))(built.landmarks, built.landmarks))
        edge = (learned <= graph.RADIUS) & ~np.eye(len(learned), dtype=bool)
        cross = edge & (true > learned + 3)
        paths = np.asarray(built.paths) / scale
        finite = np.isfinite(paths) & ~np.eye(len(paths), dtype=bool)
        ratio = paths[finite] / np.maximum(true[finite], 1e-6)
        far = finite & (true > 10)
        print(f"{RUN} at {at} member {member}: scale {scale:.2f}; edges {edge.sum()}, crossing a wall (true > learned + 3) "
              f"{cross.sum()} ({cross.sum() / max(edge.sum(), 1):.3f}); worst true over learned on an edge "
              f"{np.max(np.where(edge, true - learned, -np.inf)):.1f} steps")
        print(f"   paths / true, pairs over 10 true steps: p10 {np.percentile(paths[far] / true[far], 10):.2f} "
              f"median {np.median(paths[far] / true[far]):.2f} p90 {np.percentile(paths[far] / true[far], 90):.2f}; "
              f"unjoined pairs {(~np.isfinite(paths) & ~np.eye(len(paths), dtype=bool)).mean():.3f}")
