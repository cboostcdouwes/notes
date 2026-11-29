"""Card I4b: can a cheap measure on the time-to-goal's embedding stand in for the learned time (3.4e4 operations a
pair) when counting a place's tries? For sampled steps, kept steps before them; truth: position within half a step.
Measures: the learned time the shorter way (over the scale); the embedding's Euclidean distance; the IQE's lower
bound (per component the longest single interval, both ways). For each, recall and precision at the threshold whose
near-set is as large on average as the truth's, and at the learned time's own half step."""
import sys
from pathlib import Path

import jax
import jax.numpy as jnp
import numpy as np

from gcrl import runs, time_to_goal
from gcrl.checks import config_of
from gcrl.training import environment_of

ROOT = Path("/home/cboost/Cboost/Experiments/multivariate-gaussian-interpolation")
RUN, AT, SCALE = sys.argv[1], int(sys.argv[2]), float(sys.argv[3])
record = next(r for r in runs.records(ROOT) if r["id"] == RUN)
config = config_of(record)
environment = environment_of(record["layout"], config)
obs = runs.experience(ROOT, RUN)["position"][0, :, 0]
folder = runs.tier_folder(ROOT, "large", runs.with_outputs(ROOT, record)) / "networks"
with np.load(folder / f"{AT:07d}.npz") as arrays:
    stored = runs.networks_from(dict(arrays))
nets = {k: [(jnp.asarray(w[0]), jnp.asarray(b[0])) for w, b in layers] for k, layers in stored.items()}
E = np.asarray(jax.jit(jax.vmap(lambda o: time_to_goal.distance(config, environment).embedding(nets["time_to_goal"], o)))(obs))
to_all = jax.jit(jax.vmap(time_to_goal.between, (None, 0)))
from_all = jax.jit(jax.vmap(time_to_goal.between, (0, None)))
rng = np.random.default_rng(0)
ts = rng.integers(AT // 2, len(obs) - 1, 200)
measures = {"learned": [], "euclid": [], "lower": [], "linf": []}
truths = []
for t in ts:
    truths.append(np.linalg.norm(obs[:t, :2] - obs[t, :2], axis=-1) <= 0.25)
    measures["learned"].append(np.minimum(np.asarray(to_all(E[t], E[:t])), np.asarray(from_all(E[:t], E[t]))) / SCALE)
    diff = E[:t] - E[t]
    measures["euclid"].append(np.linalg.norm(diff.reshape(t, -1), axis=-1))
    up, down = np.maximum(diff, 0).max(-1), np.maximum(-diff, 0).max(-1)
    measures["lower"].append(np.maximum(0.5 * up.max(-1) + 0.5 * up.mean(-1), 0.5 * down.max(-1) + 0.5 * down.mean(-1)) / SCALE)
    m = np.abs(diff).max(-1)
    measures["linf"].append((0.5 * m.max(-1) + 0.5 * m.mean(-1)) / SCALE)
truth = np.concatenate(truths)
for name, values in measures.items():
    v = np.concatenate(values)
    threshold = np.quantile(v, truth.mean())
    for label, th in (("matched size", threshold),) + ((("half step", 0.5),) if name != "euclid" else ()):
        near = v <= th
        print(f"{name:8s} {label:12s} threshold {th:.3f}: recall {np.sum(near & truth) / truth.sum():.2f} "
              f"precision {np.sum(near & truth) / max(near.sum(), 1):.2f}")

# the Euclidean embedding length of a full step, measured as the graph's scale is (moved coordinates, steps that
# moved at least half a step), and how the measure does at half of it
moved = np.linalg.norm(obs[1:, :2] - obs[:-1, :2], axis=-1) / environment.step_scale
step_e = np.linalg.norm((E[1:] - E[:-1]).reshape(len(E) - 1, -1), axis=-1)
euclid_scale = np.median((step_e / np.maximum(moved, 1e-6))[moved > 0.5])
v = np.concatenate(measures["euclid"])
for factor in (0.4, 0.5, 0.6):
    near = v <= factor * euclid_scale
    print(f"euclid at {factor} of its full step ({euclid_scale:.3f}): recall {np.sum(near & truth) / truth.sum():.2f} "
          f"precision {np.sum(near & truth) / max(near.sum(), 1):.2f}")
