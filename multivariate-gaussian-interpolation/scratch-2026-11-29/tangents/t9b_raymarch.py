"""Card T9b, offline: a ray-marched occupancy step model, against the plain and measured-Fourier step models,
by partner 3's K6f leak measures. (Built on t9_blocking.py's harness.)

The model: a free move f(s, a) (an MLP of the measured-Fourier inputs, as the agent's), an occupancy o(x) in [0, 1]
over the moved coordinates only (a sigmoid of an MLP of fixed random Fourier features of x, OCC_CYCLES cycles per unit),
sampled at RAYS points along the free move; the fraction travelled t is the mean over the points of the product of
the occupancies up to each (the share of the ray before it is blocked), and the step is t f + (1 - t) h(s, a), h a
learned slide. Walls are where a function of position alone drops, which a Fourier field makes sharp.

Earlier docstring of the harness follows.

Card T9, offline: a step model with a blocking structure against the plain and the measured-Fourier step models,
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



import optax

from gcrl import networks

RAYS, OCC_FEATURES = 8, 128
OCC_CYCLES = float(sys.argv[3]) if len(sys.argv) > 3 else 2.0
low, high = env.observation_low, env.observation_high
moved = env.action_dimensions
occ_freq = OCC_CYCLES * jax.random.normal(jax.random.PRNGKey(7), (moved, OCC_FEATURES))
base_cfg = replace(config, model_fourier=64, model_fourier_measured=True, model_blocking=False)


def fit_raymarch(seed=0):
    keys = jax.random.split(jax.random.PRNGKey(seed), 3)
    size = starts.shape[1]
    params = {"move": networks.init(keys[0], [step_model.inputs(base_cfg, env), *config.hidden, 2 * size]),
              "occ": networks.init(keys[1], [2 * OCC_FEATURES, 256, 256, 1])}
    w, b = params["occ"][-1]
    params["occ"][-1] = (w, b + 4.0)  # free everywhere at the start
    # the measured frequencies, as the agent's part measures them on its first batch
    step = jnp.mean(jnp.abs(landings - starts), axis=0)
    fixed = networks.fourier(64, step_model.MEASURED_CYCLES, size) / jnp.where(step > 0, step, 1.0)[:, None]

    def predict(params, s, a):
        a = a / jnp.maximum(1.0, jnp.linalg.norm(a))
        observed = jnp.concatenate([networks.fourier_features(s, fixed),
                                    networks.single_input(s, low, high), a])
        out = networks.apply(params["move"], observed)
        free_move, slide = out[:size], out[size:]
        points = s[:moved] + scale * free_move[:moved] * (jnp.arange(1, RAYS + 1) / RAYS)[:, None]
        occupancy = jax.nn.sigmoid(jax.vmap(lambda x: networks.apply(params["occ"], networks.fourier_features(x, occ_freq))[0])(points))
        travelled = jnp.mean(jnp.cumprod(occupancy))
        return s + scale * (travelled * free_move + (1 - travelled) * slide)

    optimiser = optax.adam(config.learning_rate)
    opt = optimiser.init(params)

    def loss(params, index):
        guess = jax.vmap(lambda s, a: predict(params, s, a))(starts[index], actions[index])
        return jnp.mean(jnp.sum(((guess - landings[index]) / scale) ** 2, -1))

    def one(carry, key):
        params, opt = carry
        gradient = jax.grad(loss)(params, jax.random.randint(key, (BATCH,), 0, count))
        updates, opt = optimiser.update(gradient, opt)
        return (optax.apply_updates(params, updates), opt), None

    (params, _), _ = jax.jit(lambda c: jax.lax.scan(one, c, jax.random.split(keys[2], STEPS)))((params, opt))
    return lambda s, a: predict(params, s, a)


measure("measured fourier", fit(base_cfg))
measure(f"ray-marched, {OCC_CYCLES:g} cycles", fit_raymarch())
