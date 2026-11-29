"""Owner's question: would Gaussian attention (the multivariate Gaussian) be a better step model on embedded-blob?

Data: blob-01-s01's stored experience, seed 0 (positions; observations are the blob's images of them, exact).
Each model fitted from scratch for STEPS gradient steps of 256 uniform transitions (the run's own count of model
updates on a growing store), same data:
- "plain": the agent's step model without a Fourier layer;
- "measured": the default measured Fourier layer (64), as is (MEASURED_FLOOR 0);
- "measured floored": the same with the measured change floored at 0.1 of the largest coordinate's (about 0.003 of
  a pixel's range here);
- "attention 256": 256 keys over (the image scaled to [-1, 1], the action), diagonal precisions learned (widths),
  log priors, a locally linear value of the image's change; softmax over beta * logits, beta annealed 1 to 16;
  Adam at 1e-2.
Measure on 4,000 fresh states and random actions: the image error over the image's change (1 = no better than
predicting no move), and the readback position error in steps where the prediction reads back."""
import sys
from dataclasses import replace
from pathlib import Path

import jax
import jax.numpy as jnp
import numpy as np
import optax

from gcrl import difficulties, runs, step_model
from gcrl.checks import config_of
from gcrl.parts import Batch
from gcrl.training import environment_of

ROOT = Path("/home/cboost/Cboost/Experiments/multivariate-gaussian-interpolation")
RUN = sys.argv[1]
STEPS = int(sys.argv[2]) if len(sys.argv) > 2 else 750
BATCH, KEYS, BETA_END = 256, 256, 16.0

record = next(f for f in runs.records(ROOT) if f["id"] == runs.known(ROOT, RUN))
config = config_of(record)
env = environment_of(record["layout"], config)
scale = float(env.step_scale)
found = runs.experience(ROOT, RUN)
position, action = np.asarray(found["position"][0, :, 0]), np.asarray(found["action"][0, :, 0])
plain_env = environment_of(record["layout"], replace(config, variant="plain"))
to, _ = difficulties.blob_map(plain_env.observation_low, plain_env.observation_high, plain_env.step_scale)
images = jax.vmap(to)(jnp.asarray(position)) if position.shape[-1] == 2 else jnp.asarray(position)
starts, actions, landings = images[:-1], jnp.asarray(action[:-1]), images[1:]
count = starts.shape[0]
print(f"{RUN}: {count} transitions, observation {starts.shape[-1]}, {STEPS} gradient steps", flush=True)
batches = lambda key: jax.random.randint(key, (BATCH,), 0, count)


def fit_agent(cfg, seed=0):
    part = step_model.make(cfg, env)
    state = part.init(jax.random.PRNGKey(seed))

    def one(state, key):
        index = batches(key)
        batch = Batch(starts[index], actions[index], starts[index], jnp.ones(BATCH), (landings[index], None, None))
        return part.update(state, None, batch, key, jnp.asarray(True), {}, 0)[0], None

    state, _ = jax.jit(lambda s: jax.lax.scan(one, s, jax.random.split(jax.random.PRNGKey(seed + 1), STEPS)))(state)
    predicted = step_model.after(cfg, env)
    return lambda s, a: predicted(state.model, s, a)


def inputs_of(s, a):
    return jnp.concatenate([2 * s - 1, a / jnp.maximum(1.0, jnp.linalg.norm(a))])


def fit_attention(seed=0):
    d = starts.shape[-1] + 2
    pick = jax.random.randint(jax.random.PRNGKey(seed), (KEYS,), 0, count)
    spacing = 2.0 * KEYS ** (-1 / d)
    params = {"k": jax.vmap(inputs_of)(starts[pick], actions[pick]),
              "log_prec": jnp.full((KEYS, d), jnp.log(1.0 / spacing ** 2)), "log_prior": jnp.zeros(KEYS),
              "v": jnp.zeros((KEYS, starts.shape[-1])), "J": jnp.zeros((KEYS, starts.shape[-1], d))}

    def apply(params, x, beta):
        diff = x[None] - params["k"]
        log_prec = jnp.clip(params["log_prec"], -4.0, 14.0)
        logits = -0.5 * jnp.sum(jnp.exp(log_prec) * diff ** 2, -1) + 0.5 * jnp.sum(log_prec, -1) + params["log_prior"]
        w = jax.nn.softmax(beta * logits)
        return w @ (params["v"] + jnp.einsum("mij,mj->mi", params["J"], diff))

    optimiser = optax.adam(1e-2)
    targets = landings - starts

    def loss(params, index, beta):
        x = jax.vmap(inputs_of)(starts[index], actions[index])
        return jnp.mean(jnp.sum((jax.vmap(lambda one: apply(params, one, beta))(x) - targets[index]) ** 2, -1))

    def one(carry, key):
        params, opt, number = carry
        gradient = jax.grad(loss)(params, batches(key), BETA_END ** (number / STEPS))
        updates, opt = optimiser.update(gradient, opt)
        return (optax.apply_updates(params, updates), opt, number + 1), None

    (params, _, _), _ = jax.jit(lambda c: jax.lax.scan(one, c, jax.random.split(jax.random.PRNGKey(seed + 1), STEPS)))(
        (params, optimiser.init(params), 0))
    return lambda s, a: s + apply(params, inputs_of(s, a), BETA_END)


key = jax.random.PRNGKey(3)
fresh = jax.vmap(lambda k: env.observe(env.draw_task(k)[0]))(jax.random.split(key, 4000))
acts = jax.random.uniform(jax.random.fold_in(key, 1), (4000, 2), minval=-1, maxval=1)
acts = acts / jnp.maximum(1.0, jnp.linalg.norm(acts, axis=-1, keepdims=True))
truth = jax.jit(jax.vmap(env.true_step))(fresh, acts)
change = np.linalg.norm(np.asarray(truth - fresh), axis=-1)
moved = change > 1e-3
read = jax.jit(jax.vmap(env.observed_position))


def measure(name, step):
    guess = jax.jit(jax.vmap(step))(fresh, acts)
    ratio = np.linalg.norm(np.asarray(guess - truth), axis=-1)[moved] / change[moved]
    where = np.linalg.norm(np.asarray(read(guess) - read(truth)), axis=-1)[moved] / scale
    print(f"{name:18s} image error / change median {np.median(ratio):.2f} (10-90 % {np.percentile(ratio, 10):.2f}-"
          f"{np.percentile(ratio, 90):.2f}); readback error median {np.median(where):.3f} steps", flush=True)


measure("no move", lambda s, a: s)
measure("plain", fit_agent(replace(config, model_fourier=0)))
step_model.MEASURED_FLOOR = 0.0
measure("measured", fit_agent(replace(config, model_fourier=64, model_fourier_measured=True)))
step_model.MEASURED_FLOOR = 0.1
measure("measured floored", fit_agent(replace(config, model_fourier=64, model_fourier_measured=True)))
measure("attention 256", fit_attention())
