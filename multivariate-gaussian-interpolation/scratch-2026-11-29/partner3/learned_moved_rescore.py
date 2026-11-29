"""Card LM, rescore: joined legs (partner 1's, acting only) told the place by learned moved coordinates instead of
the environment's hint. The learned coordinates: u = o V with V the linear inverse model a ~ dO V fitted by least
squares on the run's stored steps (finding: the inverse fit gates well where the forward one does not, the noise
maze). The stored networks are scored as trained, with joined legs on hinted coordinates (where the environment has
them) and with joined legs on the learned ones (where it has them or not)."""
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
PROJECTION = None  # set per run: (D, 2) learned map, or None for the hint
original = graph.searched_time


def searched(config, environment, embed, built, scale, found=None):
    if PROJECTION is None or config.graph_cells:
        return original(config, environment, embed, built, scale, found)
    P = jnp.asarray(PROJECTION, dtype=built.landmarks.dtype)
    nearest_place = ((lambda observation: jnp.argmin(jnp.linalg.norm((built.landmarks - observation) @ P, axis=-1)))
                     if config.joined_legs else None)
    return graph.embedded_time(embed, time_to_goal.between, built, graph.RADIUS * scale,
                               smooth=config.graph_time == "smooth", softness=config.graph_softness,
                               untrusted_weight=config.graph_untrusted, nearest_place=nearest_place)


graph.searched_time = searched
for run in sys.argv[1:]:
    record = next(f for f in runs.records(ROOT) if f["id"] == runs.known(ROOT, run))
    config = config_of(record)
    env = environment_of(record["layout"], config)
    found = runs.experience(ROOT, run)
    obs, acts = found["position"][0, :, 0].astype(np.float64), found["action"][0, :, 0].astype(np.float64)
    keep = np.linalg.norm(acts[:-1], axis=-1) > 0
    d_o, a = obs[1:][keep] - obs[:-1][keep], acts[:-1][keep]
    a = a / np.maximum(1.0, np.linalg.norm(a, axis=-1, keepdims=True))
    V, *_ = np.linalg.lstsq(d_o, a, rcond=1e-3)  # cut directions the steps barely span (an embedding's spare coordinates)
    fit = 1 - np.sum((a - d_o @ V) ** 2) / np.sum((a - a.mean(0)) ** 2)
    folder = runs.tier_folder(ROOT, "large", runs.with_outputs(ROOT, record)) / "networks"
    last = sorted(int(file.stem) for file in folder.glob("*.npz"))[-1]
    with np.load(folder / f"{last:07d}.npz") as arrays:
        stored = runs.networks_from(dict(arrays))
    score = evaluation.make_scoring(config, env)
    rows = []
    for member in range(next(iter(stored.values()))[0][0].shape[0]):
        nets = {k: [(jnp.asarray(w[member]), jnp.asarray(b[member])) for w, b in v] for k, v in stored.items()}
        found_scores = {}
        choices = [("as trained", None, False), ("legs, hinted", None, True), ("legs, learned", V, True)]
        if config.variant == "embedded":  # the true projection back to the position, for comparison
            from gcrl.difficulties import embedding
            choices.append(("legs, true projection", embedding(2, 16), True))
        for name, projection, legs in choices:
            if name == "legs, hinted" and not env.moves_observation:
                continue
            PROJECTION = projection
            used = replace(config, joined_legs=legs)
            J, Jr = jax.jit(lambda: score(learner.acting_policy(used, env, nets)))()
            found_scores[name] = float(Jr)
        rows.append(found_scores)
    print(f"{run} ({record['layout']}, {config.variant}) at {last}: inverse fit R^2 {fit:.3f}; J^record per member "
          + "; ".join(f"{k} {[round(r[k], 3) for r in rows]}" for k in rows[0]), flush=True)
