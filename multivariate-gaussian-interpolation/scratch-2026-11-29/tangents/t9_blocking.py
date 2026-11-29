"""Card T9, offline: a step model with a blocking structure against the plain and the measured-Fourier step models,
by partner 3's K6f leak measures (`partner3/s2_attention_step.py`).

The blocking model (`model_blocking`): the network gives a free move f, a slide g and a fraction travelled
t = sigmoid(.), and the step is t f + (1 - t) g: where nothing blocks t = 1 and the step is the free move; a wall is
where the one scalar t drops. Each model is the agent's own step model part (`step_model.make`), fitted from scratch on
a run's whole experience for STEPS gradient steps of batches of 256 uniform transitions, at the run's learning rate.
Measures on fresh states and actions against `true_step` (errors in steps): free steps, cut steps (true travel under
0.9 of a step: error, and the share predicted more than 0.1 step farther along the aim than truth, "beyond"), and for
the one-way door, steps from within half a unit right of the door's line aimed within 60 degrees of left (error,
share predicted past the line). Operations per call by `cost_analysis`.

    systemd-run --user --scope -p MemoryMax=6G -p MemorySwapMax=0 uv run python <this file> RUN [STEPS] [GAINS]
"""
import sys
from dataclasses import replace

import gcrl  # noqa: F401

import jax
import jax.numpy as jnp
import numpy as np

from gcrl import runs, step_model
from gcrl.checks import config_of
from gcrl.parts import Batch
from gcrl.training import environment_of

RUN = sys.argv[1]
STEPS = int(sys.argv[2]) if len(sys.argv) > 2 else 2350
BATCH = 256
root = runs.repository(runs.working_tree())
record = next(found for found in runs.records(root) if found["id"] == runs.known(root, RUN))
config = config_of(record)
env = environment_of(record["layout"], config)
scale = float(env.step_scale)
found = runs.experience(root, RUN)
position, action = found["position"][0, :, 0], found["action"][0, :, 0]
starts, actions, landings = (jnp.asarray(x) for x in (position[:-1], action[:-1], position[1:]))
count = starts.shape[0]
print(f"{RUN}: {record['layout']}, variant {config.variant}, {count} transitions, {STEPS} gradient steps", flush=True)


def fit(cfg, seed=0):
    part = step_model.make(cfg, env)
    state = part.init(jax.random.PRNGKey(seed))

    def one(state, key):
        index = jax.random.randint(key, (BATCH,), 0, count)
        batch = Batch(starts[index], actions[index], starts[index], jnp.ones(BATCH), (landings[index], None, None))
        state, _ = part.update(state, None, batch, key, jnp.asarray(True), {}, 0)
        return state, None

    state, _ = jax.jit(lambda s: jax.lax.scan(one, s, jax.random.split(jax.random.PRNGKey(seed + 1), STEPS)))(state)
    predicted = step_model.after(cfg, env)
    return lambda s, a: predicted(state.model, s, a)


def ops(step):
    analysis = jax.jit(step).lower(starts[0], actions[0]).compile().cost_analysis()
    analysis = analysis[0] if isinstance(analysis, list) else analysis
    return analysis.get("flops", float("nan"))


key = jax.random.PRNGKey(3)
free = jax.vmap(env.draw_goal)(jax.random.split(key, 20000))
angles = jax.random.uniform(jax.random.fold_in(key, 1), (20000,), maxval=2 * jnp.pi)
acts = jnp.stack([jnp.cos(angles), jnp.sin(angles)], -1)
truth = np.asarray(jax.jit(jax.vmap(env.true_step))(free, acts))
travel = np.linalg.norm(truth - np.asarray(free), axis=-1) / scale
cut = travel < 0.9
door_case = None
if config.variant == "one-way-door":
    from gcrl.environment import maze_params
    from gcrl_maze import door
    one_way = door.make(maze_params(record["layout"], config.step_length, 0).maze)
    k1, k2, k3 = jax.random.split(jax.random.fold_in(key, 2), 3)
    ds = jnp.stack([one_way.at + 0.5 * jax.random.uniform(k1, (2000,)),
                    one_way.low + (one_way.high - one_way.low) * jax.random.uniform(k2, (2000,))], -1)
    da = jnp.pi + jnp.radians(60) * (2 * jax.random.uniform(k3, (2000,)) - 1)
    da = jnp.stack([jnp.cos(da), jnp.sin(da)], -1)
    door_case = (ds, da, np.asarray(jax.jit(jax.vmap(env.true_step))(ds, da)), one_way.at)


def measure(name, step):
    guess = np.asarray(jax.jit(jax.vmap(step))(free, acts))
    error = np.linalg.norm(guess - truth, axis=-1) / scale
    along_guess = np.sum((guess - np.asarray(free))[:, :2] * np.asarray(acts), -1) / scale
    along_true = np.sum((truth - np.asarray(free))[:, :2] * np.asarray(acts), -1) / scale
    leak = along_guess > along_true + 0.1
    line = f"{name:22s} free {error[~cut].mean():.3f}  cut ({cut.sum()}) {error[cut].mean():.3f} / beyond {leak[cut].mean():.2f}"
    if door_case is not None:
        ds, da, dt, at = door_case
        dg = np.asarray(jax.jit(jax.vmap(step))(ds, da))
        derr = np.linalg.norm(dg - dt, axis=-1) / scale
        line += f"  door {derr.mean():.3f} / past the line {np.mean(dg[:, 0] < at - 0.02):.2f}"
    print(line + f"  ops per call {ops(step):.3g}", flush=True)


GAINS = [float(g) for g in sys.argv[3].split(",")] if len(sys.argv) > 3 else []
if GAINS:  # only the blocking measured model, at each gain of the fraction travelled's logit
    for gain in GAINS:
        step_model.BLOCKING_GAIN = gain
        measure(f"blocking, measured, gain {gain:g}", fit(replace(config, model_fourier=64, model_fourier_measured=True,
                                                                   model_blocking=True)))
    raise SystemExit
for name, changes in (("plain", dict(model_fourier=0, model_blocking=False)),
                      ("measured fourier", dict(model_fourier=64, model_fourier_measured=True, model_blocking=False)),
                      ("blocking, plain", dict(model_fourier=0, model_blocking=True)),
                      ("blocking, measured", dict(model_fourier=64, model_fourier_measured=True, model_blocking=True))):
    measure(name, fit(replace(config, **changes)))
