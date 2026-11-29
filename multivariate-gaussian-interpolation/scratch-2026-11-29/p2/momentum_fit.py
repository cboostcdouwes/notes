"""Capacity against rule for momentum's time to an area: the run's own time-to-area network, fitted afresh to the true
time (`momentum_truth.py`'s value iteration) on the run's own experience and areas drawn as evaluation draws them,
then acted on in place of the learned one, with everything else as trained.

usage: momentum_fit.py RUN_ID [FIT_STEPS]
"""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import jax
import jax.numpy as jnp
import numpy as np
import optax

import momentum_truth as truth
from gcrl import evaluation, learner, networks, runs, time_to_area
from gcrl.checks import config_of
from gcrl.training import environment_of

run = sys.argv[1]
fit_steps = int(sys.argv[2]) if len(sys.argv) > 2 else 10_000
root = runs.repository(runs.working_tree())
record = next(r for r in runs.records(root) if r["id"] == runs.known(root, run))
config = config_of(record)
environment = environment_of(record["layout"], config)
folder = runs.tier_folder(root, "large", runs.with_outputs(root, record)) / "networks"
with np.load(sorted(folder.glob("*.npz"))[-1]) as arrays:
    stored = runs.networks_from(dict(arrays))
trained = {key: [(jnp.asarray(w[0]), jnp.asarray(b[0])) for w, b in layers] for key, layers in stored.items()}
seen = runs.experience(root, run)["position"][0, :, 0].astype(np.float32)  # (steps, observation)

GOALS, PER_GOAL = 400, 512
rng = np.random.default_rng(0)
goals = np.asarray(jax.vmap(environment.goal.draw_task)(jax.random.split(jax.random.PRNGKey(7), GOALS))[1])
states, asked, targets = [], [], []
for g in goals:
    times = np.asarray(truth.true_time(jnp.asarray(g, jnp.float32)))
    pick = seen[rng.integers(0, len(seen), PER_GOAL)]
    cells = np.asarray(truth.cell_of(jnp.asarray(pick[:, :2]), jnp.asarray(pick[:, 2:])))
    t = times[cells]
    keep = np.isfinite(t) & (t > 0)
    states.append(pick[keep]); asked.append(np.repeat(g[None], keep.sum(), 0)); targets.append(t[keep])
states, asked, targets = (jnp.asarray(np.concatenate(x)) for x in (states, asked, targets))
print(f"{len(targets)} pairs, true time median {float(jnp.median(targets)):.1f}, largest {float(targets.max()):.0f}",
      flush=True)

time_of = time_to_area.asker(config, environment)
observed, goal_inputs = environment.observation_low.shape[0], goals.shape[1]
keys = jax.random.split(jax.random.PRNGKey(1), 3)
towers = {time_to_area.NAMES[0]: networks.init(keys[0], [observed, *config.hidden, time_to_area.EMBEDDING]),
          time_to_area.NAMES[1]: networks.init(keys[1], [goal_inputs, *config.hidden, time_to_area.EMBEDDING]),
          time_to_area.NAMES[2]: networks.init(keys[2], [3 * time_to_area.EMBEDDING, *time_to_area.HEAD, 1])}
optimiser = optax.adam(config.learning_rate)
opt_state = optimiser.init(towers)


@jax.jit
def fit(towers, opt_state, key):
    pick = jax.random.randint(key, (config.batch_size,), 0, targets.shape[0])

    def loss(towers):
        found = jax.vmap(time_of(towers))(states[pick], asked[pick])
        return jnp.mean((found - targets[pick]) ** 2)
    value, grads = jax.value_and_grad(loss)(towers)
    updates, opt_state = optimiser.update(grads, opt_state)
    return optax.apply_updates(towers, updates), opt_state, value


key = jax.random.PRNGKey(2)
for number in range(fit_steps):
    key, step_key = jax.random.split(key)
    towers, opt_state, value = fit(towers, opt_state, step_key)
    if number % 2000 == 0 or number == fit_steps - 1:
        print(f"fit step {number}: squared error {float(value):.3f} steps^2", flush=True)

score = evaluation.make_scoring(config, environment, config.eval_runs)
from dataclasses import replace
settling = replace(config, settle_steps=4, settle_within=0.5)
for name, used, acting in (("as trained", trained, config), ("fitted to the truth", {**trained, **towers}, config),
                           ("fitted, settle 4 within 0.5", {**trained, **towers}, settling),
                           ("as trained, settle 4 within 0.5", trained, settling)):
    J, JR, shown = jax.jit(lambda: score(learner.acting_policy(acting, environment, used)))()
    found = []
    for r in range(config.eval_runs):
        times = truth.true_time(jnp.asarray(np.asarray(shown["goal"][r]), jnp.float32))
        found.append(truth.scores(times, np.asarray(shown["start"][r]), np.asarray(shown["observations"][r]),
                                  float(environment.reach)))
    found = np.asarray(found)
    print(f"{run} {name}: J {float(J):.3f} J^record {float(JR):.3f} (position score); with the true time J "
          f"{found[:, 0].mean():.3f} J^record {found[:, 1].mean():.3f}", flush=True)
