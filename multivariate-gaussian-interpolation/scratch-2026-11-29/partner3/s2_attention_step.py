"""S2 offline: Gaussian attention (`experiments/attention-regression`) as the step model, against the agent's plain
and Fourier step models, on a run's stored experience, by the K6f leak measures.

Data: the run's whole experience (all transitions). Each model is fitted from scratch for STEPS gradient steps of
batches of 256 uniform transitions (the stored model took about 2,350 gradient steps on a growing store, so this
is the same count on the final data), by least squares on the step in units of the step scale. Models:
- "plain": the agent's step model network (`step_model.make`, its own Adam and learning rate);
- "fourier": the same with `model_fourier` 64;
- "attention M": M keys over the normalised (position, action), 4 numbers; each key a centre, a diagonal precision
  (log, clamped as in `attention_toys`), a log prior and a locally linear value v + J (x - k) of the 2-number step;
  softmax over beta * logits with beta annealed geometrically from 1 to BETA_END; Adam at 1e-2. Keys start at
  random transitions, precisions at 1 / spacing^2 with spacing M^(-1/4) of the box.
Measures (fresh states and actions, `env.true_step` as truth): door steps (states within half a unit right of the
door's line, actions within 60 degrees of left; error in steps and share predicted past the line), cut steps (true
travel under 0.9 step: error and share predicted more than 0.1 step farther along the aim than truth), free steps.
Also the stored model. Ops per call counted with `cost_analysis` on one query.
"""
import sys
from pathlib import Path

import jax
import jax.numpy as jnp
import numpy as np
import optax

from gcrl import runs, step_model
from gcrl.checks import config_of
from gcrl.parts import Batch
from gcrl.training import environment_of
from dataclasses import replace

ROOT = Path("/home/cboost/Cboost/Experiments/multivariate-gaussian-interpolation")
RUN = sys.argv[1]
STEPS = int(sys.argv[2]) if len(sys.argv) > 2 else 2350
KEYS = [int(v) for v in (sys.argv[3].split(",") if len(sys.argv) > 3 else ["256", "1024"])]
BETA_END = float(sys.argv[4]) if len(sys.argv) > 4 else 16.0
BATCH = 256
FULL = len(sys.argv) > 5 and sys.argv[5] == "full"  # a full precision per key, P = L L^T (Cholesky), not diagonal

record = next(found for found in runs.records(ROOT) if found["id"] == runs.known(ROOT, RUN))
config = config_of(record)
env = environment_of(record["layout"], config)
scale = float(env.step_scale)
low, high = env.observation_low, env.observation_high
found = runs.experience(ROOT, RUN)
position, action = found["position"][0, :, 0], found["action"][0, :, 0]
starts, actions, landings = (jnp.asarray(x) for x in (position[:-1], action[:-1], position[1:]))
count = starts.shape[0]
print(f"{RUN}: {record['layout']}, variant {config.variant}, {count} transitions, {STEPS} gradient steps", flush=True)


def batches(key):
    return jax.random.randint(key, (BATCH,), 0, count)


# the agent's own step models
def fit_agent(cfg, seed=0):
    part = step_model.make(cfg, env)
    state = part.init(jax.random.PRNGKey(seed))

    def one(state, key):
        index = batches(key)
        batch = Batch(starts[index], actions[index], starts[index], jnp.ones(BATCH), (landings[index], None, None))
        state, _ = part.update(state, None, batch, key, jnp.asarray(True), {}, 0)
        return state, None

    state, _ = jax.jit(lambda s: jax.lax.scan(one, s, jax.random.split(jax.random.PRNGKey(seed + 1), STEPS)))(state)
    predicted = step_model.after(cfg, env)
    return lambda s, a: predicted(state.model, s, a), state.model


# Gaussian attention
LOG_PREC_MIN, LOG_PREC_MAX = -4.0, 14.0


def inputs_of(s, a):
    a = a / jnp.maximum(1.0, jnp.linalg.norm(a))
    return jnp.concatenate([2 * (s[:2] - low[:2]) / (high[:2] - low[:2]) - 1, a])


def attention_init(key, keys):
    pick = jax.random.randint(key, (keys,), 0, count)
    centres = jax.vmap(inputs_of)(starts[pick], actions[pick])
    spacing = 2.0 * keys ** (-1 / 4)
    return {"k": centres, "log_prec": jnp.full((keys, 4), jnp.log(1.0 / spacing ** 2)), "log_prior": jnp.zeros(keys),
            "v": jnp.zeros((keys, 2)), "J": jnp.zeros((keys, 2, 4)), "off": jnp.zeros((keys, 6))}


LOWER = np.tril_indices(4, -1)


def attention_apply(params, x, beta):
    diff = x[None, :] - params["k"]  # (M, 4)
    log_prec = jnp.clip(params["log_prec"], LOG_PREC_MIN, LOG_PREC_MAX)
    if FULL:  # L has sqrt(precision) on its diagonal; |P| = prod of the diagonal of L squared
        lower = jax.vmap(lambda d, off: jnp.diag(jnp.exp(0.5 * d)).at[LOWER].set(off))(log_prec, params["off"])
        projected = jnp.einsum("mji,mj->mi", lower, diff)  # L^T diff
        mahalanobis = jnp.sum(projected ** 2, -1)
    else:
        mahalanobis = jnp.sum(jnp.exp(log_prec) * diff ** 2, -1)
    logits = -0.5 * mahalanobis + 0.5 * jnp.sum(log_prec, -1) + params["log_prior"]
    w = jax.nn.softmax(beta * logits)
    values = params["v"] + jnp.einsum("mij,mj->mi", params["J"], diff)
    return w @ values


def fit_attention(keys, seed=0):
    params = attention_init(jax.random.PRNGKey(seed), keys)
    optimiser = optax.adam(1e-2)
    opt = optimiser.init(params)
    targets = (landings - starts) / scale

    def loss(params, index, beta):
        x = jax.vmap(inputs_of)(starts[index], actions[index])
        guess = jax.vmap(lambda one: attention_apply(params, one, beta))(x)
        return jnp.mean(jnp.sum((guess - targets[index]) ** 2, -1))

    def one(carry, step_key):
        params, opt, number = carry
        beta = BETA_END ** (number / STEPS)
        gradient = jax.grad(loss)(params, batches(step_key), beta)
        updates, opt = optimiser.update(gradient, opt)
        return (optax.apply_updates(params, updates), opt, number + 1), None

    (params, _, _), _ = jax.jit(lambda c: jax.lax.scan(one, c, jax.random.split(jax.random.PRNGKey(seed + 1), STEPS)))(
        (params, opt, 0))
    return lambda s, a: s.at[:2].add(scale * attention_apply(params, inputs_of(s, a), BETA_END)), params


def ops(step):
    compiled = jax.jit(step).lower(starts[0], actions[0]).compile()
    analysis = compiled.cost_analysis()
    analysis = analysis[0] if isinstance(analysis, list) else analysis
    return analysis.get("flops", float("nan"))


# measures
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
    line = f"{name:14s} free {error[~cut].mean():.3f}  cut ({cut.sum()}) {error[cut].mean():.3f} / beyond {leak[cut].mean():.2f}"
    if door_case is not None:
        ds, da, dt, at = door_case
        dg = np.asarray(jax.jit(jax.vmap(step))(ds, da))
        derr = np.linalg.norm(dg - dt, axis=-1) / scale
        line += f"  door {derr.mean():.3f} / past the line {np.mean(dg[:, 0] < at - 0.02):.2f}"
    print(line + f"  ops per call {ops(step):.3g}", flush=True)


folder = runs.tier_folder(ROOT, "large", runs.with_outputs(ROOT, record)) / "networks"
last = sorted(int(file.stem) for file in folder.glob("*.npz"))[-1]
with np.load(folder / f"{last:07d}.npz") as arrays:
    stored = runs.networks_from(dict(arrays))
stored_model = [(jnp.asarray(w[0]), jnp.asarray(b[0])) for w, b in stored["model"]]
stored_after = step_model.after(config, env)
import os
if os.environ.get("RATES"):
    for fourier in (0, 64):
        for rate in [float(r) for r in os.environ["RATES"].split(",")]:
            measure(f"f{fourier} lr{rate:g}", fit_agent(replace(config, model_fourier=fourier, learning_rate=rate))[0])
    raise SystemExit
if os.environ.get("FOURIERS"):
    for fourier in [int(f) for f in os.environ["FOURIERS"].split(",")]:
        for fscale in [float(v) for v in os.environ.get("FSCALES", "2").split(",")]:
            measure(f"f{fourier} s{fscale:g}", fit_agent(replace(config, model_fourier=fourier,
                                                                 model_fourier_scale=fscale))[0])
    raise SystemExit
if os.environ.get("POWERS"):
    for fourier in (0, 64):
        for power in [float(p) for p in os.environ["POWERS"].split(",")]:
            measure(f"f{fourier} p{power:g}", fit_agent(replace(config, model_fourier=fourier, model_loss_power=power))[0])
    raise SystemExit
measure("stored", lambda s, a: stored_after(stored_model, s, a))
measure("plain", fit_agent(replace(config, model_fourier=0))[0])
measure("fourier 64", fit_agent(replace(config, model_fourier=64))[0])
for keys in KEYS:
    measure(f"attention {keys}", fit_attention(keys)[0])
