"""K6f-set, offline: a Fourier step model whose frequencies come from a measured scale instead of declared bounds.

The step model's network (hidden as the run's, Adam at the run's rate, batch 256, least squares on the step in
units of the environment's step scale) fitted on a run's experience for STEPS gradient steps, four ways:
- "plain":      the observation scaled to [-1, 1] by the declared bounds (the agent's own);
- "bounds":     the agent's Fourier layer: 64 frequencies of deviation 2 cycles over the bounds' range of 2;
- "measured":   64 frequencies per coordinate in cycles per measured step: each coordinate divided by the median
                absolute change of that coordinate over the experience's steps, frequencies of deviation SIGMA cycles
                per such step (1/12 matches "bounds" on the maze: 1 cycle over 6 units, 12 steps of 0.5);
- "measured+raw": the same with the bounds-scaled observation beside it.
Errors on fresh states and actions against `true_step`, in units of the median true travel of a full step: all
steps, the third of steps that travel least (cut by walls in the mazes), and the rest.
"""
import os
import sys
from pathlib import Path

import jax
import jax.numpy as jnp
import numpy as np
import optax

from gcrl import networks, runs
from gcrl.checks import config_of
from gcrl.training import environment_of

ROOT = Path("/home/cboost/Cboost/Experiments/multivariate-gaussian-interpolation")
RUN = sys.argv[1]
STEPS = int(sys.argv[2]) if len(sys.argv) > 2 else 750
SIGMA = float(sys.argv[3]) if len(sys.argv) > 3 else 1 / 12
COUNT, BATCH = 64, 256
record = next(found for found in runs.records(ROOT) if found["id"] == runs.known(ROOT, RUN))
config = config_of(record)
env = environment_of(record["layout"], config)
low, high, scale = env.observation_low, env.observation_high, env.step_scale
found = runs.experience(ROOT, RUN)
# the observation: the stored "position" is the environment's observation for these worlds
FIRST = int(os.environ.get("FIRST", "0")) or None  # only the experience's first steps
obs = np.asarray(found["position"][0, :FIRST, 0])
acts = np.asarray(found["action"][0, :FIRST, 0])
starts, actions, landings = jnp.asarray(obs[:-1]), jnp.asarray(acts[:-1]), jnp.asarray(obs[1:])
measured = np.median(np.abs(np.diff(obs, axis=0)), axis=0)
measured = jnp.asarray(np.where(measured > 0, measured, 1.0))
print(f"{RUN}: {record['layout']} {config.variant} {starts.shape}, measured step per coordinate {np.round(np.asarray(measured), 3)}",
      flush=True)
CUT_WEIGHT = float(os.environ.get("CUT_WEIGHT", "0"))  # extra weight of a step that went less than 0.9 of its aim
aimed = np.minimum(np.linalg.norm(acts[:-1], axis=-1), 1.0) * float(scale)
went = np.linalg.norm(obs[1:, :2] - obs[:-1, :2], axis=-1)
weights = jnp.asarray(1.0 + CUT_WEIGHT * (went < 0.9 * aimed))
free_step = jnp.asarray((went >= 0.98 * aimed) & (aimed > 0)).astype(jnp.float32)  # travelled its whole aim
print(f"  kept steps cut short: {np.mean(went < 0.9 * aimed):.2f}, extra weight {CUT_WEIGHT}", flush=True)
base = jax.random.normal(jax.random.PRNGKey(networks.FOURIER_KEY), (obs.shape[1], COUNT))


def features(kind, o, gain=None):
    raw = networks.single_input(o, low, high)
    if kind.startswith("gated"):  # raw beside measured Fourier features times a learned gain that starts at 0;
        slow = float(kind[5:] or 1)  # "gatedK": the gain learns K times slower
        return jnp.concatenate([gain / slow * networks.fourier_features(o / measured, SIGMA * base), raw])
    if kind == "plain":
        return raw
    if kind == "bounds":
        return networks.fourier_features(raw, 2.0 * base)
    fourier = networks.fourier_features(o / measured, SIGMA * base)
    return fourier if kind == "measured" else jnp.concatenate([fourier, raw])


def fit(kind):
    size = features(kind, starts[0], jnp.zeros(1)).shape[0] + 2
    hidden = tuple(int(h) for h in os.environ["HIDDEN"].split(",")) if os.environ.get("HIDDEN") else config.hidden
    model = {"net": networks.init(jax.random.PRNGKey(0), [size, *hidden, obs.shape[1]]), "gain": jnp.zeros(1)}
    optimiser = optax.adam(float(os.environ.get("RATE", config.learning_rate)))
    opt = optimiser.init(model)

    def predict(model, o, a):
        a = a / jnp.maximum(1.0, jnp.linalg.norm(a))
        return o + scale * networks.apply(model["net"], jnp.concatenate([features(kind, o, model["gain"]), a]))

    def loss(model, index):
        guess = jax.vmap(lambda o, a: predict(model, o, a))(starts[index], actions[index])
        return jnp.mean(weights[index] * jnp.sum(((guess - landings[index]) / scale) ** 2, -1))

    SUB = float(os.environ.get("SUBSTEPS", "0"))  # share of each batch replaced by sub-steps of unobstructed steps

    def loss_sub(model, index, key):
        # a stored step that travelled its whole aim, taken at a fraction t of its action: s + t (s' - s)
        t = jax.random.uniform(key, (index.shape[0], 1), minval=0.25, maxval=1.0)
        s0, a0, s1 = starts[index], actions[index], landings[index]
        guess = jax.vmap(lambda o, a: predict(model, o, a))(s0, t * a0)
        target = s0.at[:, :2].add(t * (s1 - s0)[:, :2]) if s0.shape[1] > 2 else s0 + t * (s1 - s0)
        return jnp.sum(free_step[index] * jnp.sum(((guess - target) / scale) ** 2, -1)) / jnp.maximum(
            jnp.sum(free_step[index]), 1)

    def one(carry, key):
        model, opt = carry
        if SUB:
            k1, k2, k3 = jax.random.split(key, 3)
            n_sub = int(BATCH * SUB)
            index = jax.random.randint(k1, (BATCH - n_sub,), 0, starts.shape[0])
            sub = jax.random.randint(k2, (n_sub,), 0, starts.shape[0])
            gradient = jax.grad(lambda m: (loss(m, index) * (BATCH - n_sub) + loss_sub(m, sub, k3) * n_sub) / BATCH)(model)
            updates, opt = optimiser.update(gradient, opt)
            return (optax.apply_updates(model, updates), opt), None
        gradient = jax.grad(loss)(model, jax.random.randint(key, (BATCH,), 0, starts.shape[0]))
        updates, opt = optimiser.update(gradient, opt)
        return (optax.apply_updates(model, updates), opt), None

    (model, _), _ = jax.jit(lambda c: jax.lax.scan(one, c, jax.random.split(jax.random.PRNGKey(1), STEPS)))((model, opt))
    return lambda o, a: predict(model, o, a)


key = jax.random.PRNGKey(3)
free = jax.vmap(env.observe)(jax.vmap(lambda k: env.draw_task(k)[0])(jax.random.split(key, 8000)))
angles = jax.random.uniform(jax.random.fold_in(key, 1), (8000,), maxval=2 * jnp.pi)
qa = jnp.stack([jnp.cos(angles), jnp.sin(angles)], -1)
if os.environ.get("SHORT"):  # actions of random length under a full step, as straight at a goal nearer than a step
    qa = qa * jax.random.uniform(jax.random.fold_in(key, 2), (8000, 1), minval=0.05, maxval=0.9)
truth = np.asarray(jax.jit(jax.vmap(env.true_step))(free, qa))
travel = np.linalg.norm(truth - np.asarray(free), axis=-1)
unit = float(scale)  # errors in units of the declared full step (the car turns or stops on some actions)
cut = travel < np.quantile(travel, 1 / 3)
nearest = np.concatenate([np.min(np.linalg.norm(np.asarray(free)[i:i + 500, None] - obs[None, ::2], axis=-1), axis=1)
                          for i in range(0, free.shape[0], 500)])
seen = nearest <= np.quantile(nearest, 0.5)
print(f"  test states: median distance to the experience {np.median(nearest):.3f}; 'seen' = the nearer half", flush=True)
import os
for kind in os.environ.get("KINDS", "plain,bounds,measured,measured+raw,gated").split(","):
    guess = np.asarray(jax.jit(jax.vmap(fit(kind)))(free, qa))
    error = np.linalg.norm(guess - truth, axis=-1) / unit
    print(f"  {kind:13s} all {error.mean():.3f}  shortest third {error[cut].mean():.3f}  rest {error[~cut].mean():.3f}"
          f"  seen {error[seen].mean():.3f}  unseen {error[~seen].mean():.3f}", flush=True)
