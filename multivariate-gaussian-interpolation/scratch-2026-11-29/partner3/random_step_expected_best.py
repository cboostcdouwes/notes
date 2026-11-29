"""K5: J and J^record on the random step with the best step taken in expectation over the step's noise, as
`PROBLEM_STATEMENT.md` defines it (min over a of E over s' ~ P(. | s, a) of the cost), instead of the noiseless best
step the variant keeps (the cost less a step length).

The expected best is estimated per state: 64 directions plus the action straight at the goal (and each at half and
quarter length), each with the same NOISE draws of the action noise, the least mean cost. Actors: the perfect one
(true time and the noiseless step), the perfect one in expectation (true time averaged over the same draws), and
the random-step run's stored networks as trained.
"""
import sys
from pathlib import Path

import jax
import jax.numpy as jnp
import numpy as np

from gcrl import evaluation, learner, runs
from gcrl.actions import candidates, searcher
from gcrl.checks import config_of
from gcrl.environment import RANDOM_STEP_SPREAD, world
from gcrl.training import environment_of

ROOT = Path("/home/cboost/Cboost/Experiments/multivariate-gaussian-interpolation")
RUN = sys.argv[1] if len(sys.argv) > 1 else "20261128-231917-random-step-now"
NOISE = 64
record = next(found for found in runs.records(ROOT) if found["id"] == runs.known(ROOT, RUN))
config = config_of(record)
noisy = environment_of(record["layout"], config)
plain = world(record["layout"], config.step_length, config.max_steps)
true_time, true_step, scale = plain.true_steps, plain.true_step, plain.step_scale
draws = RANDOM_STEP_SPREAD * jax.random.normal(jax.random.PRNGKey(12345), (NOISE, 2))


def expected_time(state_obs, action, goal):
    return jnp.mean(jax.vmap(lambda n: true_time(true_step(state_obs, action + n), goal))(draws))


def expected_best(observation, goal):
    weighed = candidates(observation, goal, scale, 64, True, 3)
    return jnp.min(jax.vmap(lambda a: expected_time(observation, a, goal))(weighed)) * scale


def scores(states, start, goal, best_noise):
    after = jax.vmap(lambda state: noisy.cost(state, goal))(states)
    before = jnp.concatenate([noisy.cost(start, goal)[None], after[:-1]])
    best_plain = jnp.maximum(before - scale, 0.0)
    record = jax.lax.cummin(jnp.concatenate([before[:1], after]))
    drop = record[:-1] - record[1:]
    arrived = jnp.cumsum(before <= noisy.reach) > 0
    out = {}
    for name, best in (("noiseless best", best_plain), ("expected best", best_noise)):
        out[name] = (jnp.mean(after - best), jnp.mean(jnp.where(arrived, 0.0, (before - best) - drop)))
    return out


starts, goals = evaluation.tasks(config, noisy)
keys = jax.vmap(lambda key: jax.random.fold_in(key, 1))(evaluation.task_keys(config))
best_of = jax.jit(lambda origins, goals_: jax.lax.map(lambda og: expected_best(*og), (origins, goals_), batch_size=8))


def score(act):
    states = jax.jit(lambda: jax.lax.map(
        lambda task: evaluation.rollout(noisy, act, *task, config.horizon), (starts, goals, keys), batch_size=10))()
    origins = jnp.concatenate([starts.position[:, None], states.position[:, :-1]], axis=1)  # (runs, horizon, 2)
    flat = best_of(origins.reshape(-1, 2), jnp.repeat(goals, config.horizon, axis=0)).reshape(origins.shape[:2])
    found = jax.jit(jax.vmap(scores))(states, starts, goals, flat)
    return {name: tuple(jnp.mean(v) for v in values) for name, values in found.items()}


def expectation_actor(observation, goal):
    weighed = candidates(observation, goal, scale, 64, True, 3)
    return weighed[jnp.argmin(jax.vmap(lambda a: expected_time(observation, a, goal))(weighed))]


folder = runs.tier_folder(ROOT, "large", runs.with_outputs(ROOT, record)) / "networks"
last = sorted(int(file.stem) for file in folder.glob("*.npz"))[-1]
with np.load(folder / f"{last:07d}.npz") as arrays:
    stored = runs.networks_from(dict(arrays))
networks = {key: [(jnp.asarray(w[0]), jnp.asarray(b[0])) for w, b in layers] for key, layers in stored.items()}

for name, act in (("true time, noiseless step", searcher(true_time, true_step, scale, 64, True, 1)),
                  ("true time in expectation", expectation_actor),
                  (f"as trained at {last}", learner.acting_policy(config, noisy, networks))):
    found = score(act)
    print(name, {k: f"J {float(v[0]):.4f} J^record {float(v[1]):.4f}" for k, v in found.items()}, flush=True)
