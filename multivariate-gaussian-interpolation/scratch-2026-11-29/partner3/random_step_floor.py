"""K5: what J^record the random step leaves to a perfect actor, and where the learned agent loses.

Scored on the random-step run's evaluation tasks (layout-01, 50 runs): search over 64 directions plus the action
straight at the goal, with the plain maze's true time (geodesic, in steps) and the step without randomness, on the
random-step maze and on the plain one; then the stored networks of the random-step run with each truth swapped in.
"""
import sys
from dataclasses import replace
from functools import partial
from pathlib import Path

import jax
import jax.numpy as jnp
import numpy as np

from gcrl import evaluation, learner, runs, step_model, time_to_goal
from gcrl.actions import searcher
from gcrl.checks import config_of
from gcrl.environment import world
from gcrl.training import environment_of

ROOT = Path("/home/cboost/Cboost/Experiments/multivariate-gaussian-interpolation")
RUN = sys.argv[1] if len(sys.argv) > 1 else "20261128-231917-random-step-now"
record = next(found for found in runs.records(ROOT) if found["id"] == runs.known(ROOT, RUN))
config = config_of(record)
noisy = environment_of(record["layout"], config)
plain = world(record["layout"], config.step_length, config.max_steps)
true_time, true_step, scale = plain.true_steps, plain.true_step, plain.step_scale
print(RUN, config.variant, "eval runs", config.eval_runs, "horizon", config.horizon)

for name, env in (("random step", noisy), ("plain", plain)):
    score = evaluation.make_scoring(config, env)
    for lengths in (1, 3):
        act = searcher(true_time, true_step, scale, 64, True, lengths)
        J, Jr = jax.jit(lambda: score(act))()
        print(f"{name:12s} true time + true step, lengths {lengths}: J {float(J):.4f} J^record {float(Jr):.4f}")

folder = runs.tier_folder(ROOT, "large", runs.with_outputs(ROOT, record)) / "networks"
last = sorted(int(file.stem) for file in folder.glob("*.npz"))[-1]
with np.load(folder / f"{last:07d}.npz") as arrays:
    stored = runs.networks_from(dict(arrays))
networks = {key: [(jnp.asarray(w[0]), jnp.asarray(b[0])) for w, b in layers] for key, layers in stored.items()}
pair = time_to_goal.distance(config, noisy).pair
predicted = step_model.after(config, noisy)
own_time = lambda s, g: pair(networks["time_to_goal"], s, g)
own_step = lambda s, a: predicted(networks["model"], s, a)
score = evaluation.make_scoring(config, noisy)
for label, t, m in (("learned time + learned step", own_time, own_step), ("true time + learned step", true_time, own_step),
                    ("learned time + true step", own_time, true_step)):
    J, Jr = jax.jit(lambda: score(searcher(t, m, scale, 64, True, 1)))()
    print(f"step {last}: {label} (plain search): J {float(J):.4f} J^record {float(Jr):.4f}")
J, Jr = jax.jit(lambda: score(learner.acting_policy(config, noisy, networks)))()
print(f"step {last}: as trained (LRTA* and graph): J {float(J):.4f} J^record {float(Jr):.4f}")
