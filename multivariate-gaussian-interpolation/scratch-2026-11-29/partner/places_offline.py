"""Card I4b's offline check: on the noise maze, which kept steps count as tries from a place?

For sampled steps t of the stored experience, the kept steps before t that count as near t: by position alone (the
truth: within half a step, 0.25 units, of the first two coordinates), by raw observation distance (now:
`collection.local_tries`), by the learned time in either direction at the stored networks (within half a full step,
the graph's scale), and by the learned time's cheap lower bound (per component the longest single interval).
Reported: recall and precision against the truth, and how often the least-tried sector's count is 0 (open_here)."""
import sys
from pathlib import Path

import jax
import jax.numpy as jnp
import numpy as np

from gcrl import runs, time_to_goal, graph
from gcrl.checks import config_of
from gcrl.training import environment_of

ROOT = Path("/home/cboost/Cboost/Experiments/multivariate-gaussian-interpolation")
RUN = sys.argv[1] if len(sys.argv) > 1 else "20261128-222348-probe-noise"
AT = int(sys.argv[2]) if len(sys.argv) > 2 else 2692
record = next(r for r in runs.records(ROOT) if r["id"] == RUN)
config = config_of(record)
environment = environment_of(record["layout"], config)
found = runs.experience(ROOT, RUN)
obs = found["position"][0, :, 0]
act = found["action"][0, :, 0]
folder = runs.tier_folder(ROOT, "large", runs.with_outputs(ROOT, record)) / "networks"
with np.load(folder / f"{AT:07d}.npz") as arrays:
    stored = runs.networks_from(dict(arrays))
nets = {k: [(jnp.asarray(w[0]), jnp.asarray(b[0])) for w, b in layers] for k, layers in stored.items()}
_, scale = graph.from_networks(nets)
scale = float(sys.argv[3]) if len(sys.argv) > 3 else float(scale)  # a scale measured on the moved coordinates (I4c)
embed = jax.jit(jax.vmap(lambda o: time_to_goal.distance(config, environment).embedding(nets["time_to_goal"], o)))
E = np.asarray(embed(jnp.asarray(obs)))
to_all = jax.jit(jax.vmap(time_to_goal.between, (None, 0)))
from_all = jax.jit(jax.vmap(time_to_goal.between, (0, None)))


def lower(a, b):  # IQE lower bound of d(a, b): per component the longest single interval
    m = np.maximum(b - a, 0).max(axis=-1)
    return 0.5 * m.max(axis=-1) + 0.5 * m.mean(axis=-1)


def sector(a, n=8):
    angle = np.mod(np.arctan2(a[..., 1], a[..., 0]), 2 * np.pi)
    return np.minimum((angle / (2 * np.pi) * n).astype(int), n - 1)


print(f"run {RUN} networks at {AT}, scale {scale:.3f}, obs dims {obs.shape[1]}")
rng = np.random.default_rng(0)
ts = rng.integers(AT // 2, min(AT + 1300, len(obs) - 1), 300)
rows = {k: [] for k in ("raw", "learned", "lower")}
opens = {k: [] for k in ("truth", "raw", "learned", "lower")}
agree = {k: [] for k in ("raw", "learned", "lower")}
sizes = {k: [] for k in ("truth", "raw", "learned", "lower")}
for t in ts:
    p, P = obs[t], obs[:t]
    truth = np.linalg.norm(P[:, :2] - p[:2], axis=-1) <= 0.25
    raw = np.linalg.norm(P - p, axis=-1) <= 0.25
    d = np.minimum(np.asarray(to_all(E[t], E[:t])), np.asarray(from_all(E[:t], E[t])))
    learned = d <= 0.5 * scale
    lb = np.maximum(lower(E[t][None], E[:t]), lower(E[:t], E[t][None]))
    low = lb <= 0.5 * scale
    sec = sector(act[:t])
    counts = {}
    for name, near in (("truth", truth), ("raw", raw), ("learned", learned), ("lower", low)):
        counts[name] = np.bincount(sec[near], minlength=8)
        opens[name].append(counts[name].min() == 0)
        sizes[name].append(near.sum())
    for name, near in (("raw", raw), ("learned", learned), ("lower", low)):
        rows[name].append(((near & truth).sum() / max(truth.sum(), 1), (near & truth).sum() / max(near.sum(), 1)))
        agree[name].append(opens[name][-1] == opens["truth"][-1])
for name in rows:
    r = np.asarray(rows[name])
    print(f"{name:8s} recall {r[:, 0].mean():.2f} precision {r[:, 1].mean():.2f} near-set size {np.mean(sizes[name]):.1f}"
          f" open {np.mean(opens[name]):.2f} (truth {np.mean(opens['truth']):.2f}) open agrees {np.mean(agree[name]):.2f}")
print(f"truth near-set size {np.mean(sizes['truth']):.1f}")
