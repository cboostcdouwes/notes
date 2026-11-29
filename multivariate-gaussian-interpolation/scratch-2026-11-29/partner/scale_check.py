"""The graph's scale (learned time of a full step) as stored, against the same median measured with each kept step's
travel on the moved coordinates only (the first two) and on the whole observation (as `graph.step_scale` is fed)."""
import sys
from pathlib import Path

import jax
import jax.numpy as jnp
import numpy as np

from gcrl import runs, time_to_goal, graph
from gcrl.checks import config_of
from gcrl.training import environment_of

ROOT = Path("/home/cboost/Cboost/Experiments/multivariate-gaussian-interpolation")
for RUN, AT in zip(sys.argv[1::2], sys.argv[2::2]):
    AT = int(AT)
    record = next(r for r in runs.records(ROOT) if r["id"] == RUN)
    config = config_of(record)
    environment = environment_of(record["layout"], config)
    obs = runs.experience(ROOT, RUN)["position"][0, :AT, 0]
    folder = runs.tier_folder(ROOT, "large", runs.with_outputs(ROOT, record)) / "networks"
    with np.load(folder / f"{AT:07d}.npz") as arrays:
        stored = runs.networks_from(dict(arrays))
    nets = {k: [(jnp.asarray(w[0]), jnp.asarray(b[0])) for w, b in layers] for k, layers in stored.items()}
    _, scale = graph.from_networks(nets)
    emb = lambda o: time_to_goal.distance(config, environment).embedding(nets["time_to_goal"], o)
    d = np.asarray(jax.jit(jax.vmap(lambda a, b: time_to_goal.between(emb(a), emb(b))))(obs[:-1], obs[1:]))
    moved = np.linalg.norm(obs[1:, :2] - obs[:-1, :2], axis=-1) / environment.step_scale
    whole = np.linalg.norm(obs[1:] - obs[:-1], axis=-1) / environment.step_scale
    on = lambda travel: np.median((d / np.maximum(travel, 1e-6))[travel > 0.5])
    print(f"{RUN} at {AT}: stored scale {float(scale):.3f}; by moved coordinates {on(moved):.3f}; by whole "
          f"observation {on(whole):.3f}; median whole travel {np.median(whole):.2f} steps, moved {np.median(moved):.2f}")
