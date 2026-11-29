"""K6d offline: the graph's edges only where experience walked them.

The stored graph at the last evaluation joins landmarks whose learned time is within RADIUS (times the scale); the
door's wrong-way pairs have a learned time of 1.5 steps, so the graph crosses the door the wrong way. Here an edge
l -> l' is kept only where the run's experience went from a place owned by l (nearest landmark by the least learned
time in either direction) to one owned by l' within K steps. Scored as trained (LRTA*, smooth graph time) with the
stored networks, the graph's paths recomputed. Also the plain maze's run, where it should change little.
"""
import sys
from dataclasses import replace
from pathlib import Path

import jax
import jax.numpy as jnp
import numpy as np

from gcrl import evaluation, graph, learner, runs, time_to_goal
from gcrl.checks import config_of
from gcrl.training import environment_of

ROOT = Path("/home/cboost/Cboost/Experiments/multivariate-gaussian-interpolation")
RUN = sys.argv[1] if len(sys.argv) > 1 else "20261128-231918-one-way-door-now"
record = next(found for found in runs.records(ROOT) if found["id"] == runs.known(ROOT, RUN))
config = config_of(record)
env = environment_of(record["layout"], config)
asked = time_to_goal.distance(config, env)

folder = runs.tier_folder(ROOT, "large", runs.with_outputs(ROOT, record)) / "networks"
last = sorted(int(file.stem) for file in folder.glob("*.npz"))[-1]
with np.load(folder / f"{last:07d}.npz") as arrays:
    stored = runs.networks_from(dict(arrays))
networks = {key: [(jnp.asarray(w[0]), jnp.asarray(b[0])) for w, b in layers] for key, layers in stored.items()}
(landmarks, paths), (scale, _) = networks["graph"]
scale = float(np.asarray(scale).reshape(()))
encoder = networks["time_to_goal"]
embed = jax.jit(jax.vmap(lambda o: asked.embedding(encoder, o)))
pairs = jax.jit(jax.vmap(jax.vmap(time_to_goal.between, (None, 0)), (0, None)))
marks = embed(landmarks)
between = np.asarray(pairs(marks, marks))
weights = np.where(between <= graph.RADIUS * scale, np.maximum(between, 1e-6), np.inf)
np.fill_diagonal(weights, np.inf)
print(f"{RUN} at {last}: {landmarks.shape[0]} landmarks, scale {scale:.3f}, edges {np.isfinite(weights).sum()}")

found = runs.experience(ROOT, RUN)
positions = jnp.asarray(found["position"][0, :, 0])
embedded = embed(positions)
nearest_mark = jax.jit(lambda e: jnp.argmin(jnp.minimum(pairs(e, marks), pairs(marks, e).T), axis=1))
owner = np.concatenate([np.asarray(nearest_mark(embedded[i:i + 250])) for i in range(0, embedded.shape[0], 250)])
score = evaluation.make_scoring(config, env)


def scored(paths_, **changes):
    used = dict(networks)
    used["graph"] = [(landmarks, jnp.asarray(paths_, dtype=jnp.float32)), networks["graph"][1]]
    J, Jr = jax.jit(lambda: score(learner.acting_policy(replace(config, **changes), env, used)))()
    return float(J), float(Jr)


walked = np.zeros_like(weights, dtype=bool)
for k in range(1, 5):
    walked[owner[:-k], owner[k:]] = True
walked_paths = np.asarray(graph.shortest_paths(jnp.asarray(np.where(walked, weights, np.inf))))
SETTINGS = {"smooth (as trained)": {}, "smooth, untrusted 20": {"graph_untrusted": 20.0},
            "nearest T": {"graph_time": "nearest", "graph_softness": 0.0}}
BUILT_RADIUS = graph.RADIUS
for radius in [float(r) for r in (sys.argv[2].split(",") if len(sys.argv) > 2 else ["3", "1", "0.5"])]:
    graph.RADIUS = radius  # the acting radius only: the edges above were joined at the built radius
    for name, changes in SETTINGS.items():
        a, b = scored(paths, **changes)[1], scored(walked_paths, **changes)[1]
        print(f"acting radius {radius}, {name}: stored graph J^record {a:.4f}; walked edges (K 4) {b:.4f}", flush=True)
graph.RADIUS = BUILT_RADIUS
