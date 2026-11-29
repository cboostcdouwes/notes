"""Card L2h: how far the smooth T's soft minimum (softness 0.5 full steps over 1 + 256 routes) lies below its hard
minimum, in full steps, for pairs of free states by their true time; and how often T is at most one full step
(where LRTA* spares a place) while the true time is 3 or more."""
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
starts = jax.vmap(lambda k: environment.draw_task(k)[0])(jax.random.split(jax.random.PRNGKey(5), 300))
goals = jax.vmap(lambda k: environment.draw_task(k)[0])(jax.random.split(jax.random.PRNGKey(6), 300))
s, g = jax.vmap(environment.observe)(starts), jax.vmap(environment.observe)(goals)
true = np.asarray(jax.vmap(environment.true_steps)(s, g))
OVERRIDE = {int(a): float(b) for a, b in (item.split("=") for item in sys.argv[2:] if "=" in item)}
for at in (int(item.split("=")[0]) for item in sys.argv[2:]):
    with np.load(folder / f"{at:07d}.npz") as arrays:
        stored = runs.networks_from(dict(arrays))
    nets = {k: [(jnp.asarray(w[0]), jnp.asarray(b[0])) for w, b in layers] for k, layers in stored.items()}
    built, scale = graph.from_networks(nets)
    if OVERRIDE.get(at):  # the scale measured by observed travel (`scale_check.py`), in place of the stored one, and
        # the graph's edges rebuilt with it (within RADIUS of that scale)
        from scipy.sparse.csgraph import csgraph_from_dense, shortest_path
        scale = jnp.asarray(OVERRIDE[at])
        e = jax.vmap(lambda o: time_to_goal.distance(config, environment).embedding(nets["time_to_goal"], o))
        marks = e(built.landmarks)
        apart = np.asarray(jax.vmap(jax.vmap(time_to_goal.between, (None, 0)), (0, None))(marks, marks), np.float64)
        weights = np.where(apart <= graph.RADIUS * float(scale), np.maximum(apart, 1e-6), np.inf)
        np.fill_diagonal(weights, np.inf)
        built = graph.Graph(built.landmarks, jnp.asarray(shortest_path(csgraph_from_dense(weights, null_value=np.inf),
                                                                       method="D"), jnp.float32))
    emb = lambda o: time_to_goal.distance(config, environment).embedding(nets["time_to_goal"], o)
    make = lambda soft: jax.jit(lambda a, b: jax.lax.map(lambda pair: graph.embedded_time(emb, time_to_goal.between, built, graph.RADIUS * scale,
                                                              smooth=True, softness=soft,
                                                              untrusted_weight=config.graph_untrusted)(*pair),
                                                         (a, b), batch_size=10))
    soft, hard = np.asarray(make(config.graph_softness)(s, g)) / float(scale), np.asarray(make(0.0)(s, g)) / float(scale)
    gap = hard - soft
    far = true >= 3
    mid = (true >= 3) & (true <= 10)
    raw = np.asarray(jax.lax.map(lambda pair: time_to_goal.between(emb(pair[0]), emb(pair[1])), (s, g),
                                 batch_size=50)) / float(scale)
    print(f"{RUN} at {at}: scale {float(scale):.2f}; learned / true at 3-10 true steps: d {np.median(raw[mid] / true[mid]):.2f}, "
          f"soft T {np.median(soft[mid] / true[mid]):.2f}; d <= 1 step though 3+ true {np.mean(raw[far] <= 1):.3f}")
    print(f"{RUN} at {at}: hard - soft in full steps p10 {np.percentile(gap, 10):.2f} median {np.median(gap):.2f} "
          f"p90 {np.percentile(gap, 90):.2f}; T <= 1 step though 3+ true steps: soft {np.mean(soft[far] <= 1):.3f}, "
          f"hard {np.mean(hard[far] <= 1):.3f}; soft T < 0: {np.mean(soft < 0):.3f}")
