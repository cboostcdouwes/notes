"""How the learned time on the noise maze grows with true distance: for random pairs of kept steps, the learned
time in full steps (the shorter way, over the graph's scale) by the distance between their positions, in steps.
If the learned time has a floor from the noise coordinate, pairs at the same position sit on it."""
import sys
from pathlib import Path

import jax
import jax.numpy as jnp
import numpy as np

from gcrl import runs, time_to_goal, graph
from gcrl.checks import config_of
from gcrl.training import environment_of

ROOT = Path("/home/cboost/Cboost/Experiments/multivariate-gaussian-interpolation")
RUN, AT = sys.argv[1], int(sys.argv[2])
record = next(r for r in runs.records(ROOT) if r["id"] == RUN)
config = config_of(record)
environment = environment_of(record["layout"], config)
obs = runs.experience(ROOT, RUN)["position"][0, :, 0]
folder = runs.tier_folder(ROOT, "large", runs.with_outputs(ROOT, record)) / "networks"
with np.load(folder / f"{AT:07d}.npz") as arrays:
    stored = runs.networks_from(dict(arrays))
nets = {k: [(jnp.asarray(w[0]), jnp.asarray(b[0])) for w, b in layers] for k, layers in stored.items()}
_, scale = graph.from_networks(nets)
scale = float(scale)
emb = lambda o: time_to_goal.distance(config, environment).embedding(nets["time_to_goal"], o)
d = jax.jit(jax.vmap(lambda a, b: time_to_goal.between(emb(a), emb(b))))
rng = np.random.default_rng(0)
i, j = rng.integers(0, len(obs), (2, 200_000))
pos = np.linalg.norm(obs[i, :2] - obs[j, :2], axis=-1) / 0.5
keep = pos < 4
i, j, pos = i[keep], j[keep], pos[keep]
t = np.minimum(np.asarray(d(obs[i], obs[j])), np.asarray(d(obs[j], obs[i]))) / scale
print(f"{RUN} at {AT}: scale {scale:.3f}, {len(i)} pairs within 4 steps")
for lo, hi in ((0, 0.25), (0.25, 0.5), (0.5, 1), (1, 1.5), (1.5, 2), (2, 3), (3, 4)):
    s = (pos >= lo) & (pos < hi)
    q = np.percentile(t[s], [10, 50, 90])
    print(f"  true {lo:4.2f}-{hi:4.2f} steps: n {s.sum():6d}  learned p10 {q[0]:.2f} p50 {q[1]:.2f} p90 {q[2]:.2f}")
if obs.shape[1] > 2:
    same = obs[i].copy(); same[:, 2] = obs[j, 2]  # i's position with j's noise
    s = pos < 4
    t0 = np.minimum(np.asarray(d(obs[i], same)), np.asarray(d(same, obs[i]))) / scale
    print(f"  same position, other noise: learned p10 {np.percentile(t0, 10):.2f} p50 {np.median(t0):.2f} p90 {np.percentile(t0, 90):.2f}")
