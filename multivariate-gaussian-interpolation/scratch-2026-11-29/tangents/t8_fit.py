"""Cards T8a and T8b, offline check 1: can a cone envelope or Gaussian attention with goal-made linear values hold
layout-03's true time better per operation than the agent's IQE, fitted the same way?

Data: run 20261128-222123-probe-03's stored positions (12,000); training pairs drawn uniformly from them (state,
goal), their true time `environment.true_steps` (a pool of POOL pairs, measured once); held-out pairs likewise.
Each model is fitted by Adam on the mean squared error in steps, batch 256, STEPS gradient steps.
Models:
  iqe        the agent's time-to-goal (`time_to_goal.distance(config, environment).pair`), fresh encoder of the run's
             shapes, the run's learning rate.
  cones K    T8a: K apexes c_k (moved coordinates, start at stored positions), cone |s - c_k| / L; a goal head (MLP
             of g, 2 x 256) gives each apex its offset o_k(g) >= 0 (softplus); each apex a visibility gate
             v_k(s) = prod over H half-planes of sigmoid(beta (n . s - b)); the goal itself is one more apex, its gate
             a sigmoid of an MLP of (s, g); T = softmin_tau over apexes of cone + offset + (1 - v) * BIG; beta and
             1/tau annealed.
  attention K  T8b: K keys mu_k with a full precision each (Cholesky) and a log prior; w(s) = softmax over keys of
             beta (prior - |L^T (s - mu)|^2), beta annealed; a goal head gives each key a value a_k(g) and a
             gradient b_k(g): T = sum_k w_k (a_k + b_k . (s - mu_k)).
Measures on held-out pairs: MSE; walled pairs (true - straight >= 3 steps) median |error| / true; the far ratio
(median learned / true at 40 to 70 true steps); operations per call (`operations.flops` of one pair). For the
attention, whether keys gather at walls: the share of keys within 0.25 of a wall against stored positions.

    systemd-run --user --scope -p MemoryMax=6G -p MemorySwapMax=0 uv run python <this file> [STEPS] [MODELS]
"""
import sys
import time as clock

import gcrl  # noqa: F401

import jax
import jax.numpy as jnp
import numpy as np
import optax

from gcrl import checks, networks, operations, runs, time_to_goal
from gcrl.environment import maze_params, world
from gcrl_maze.geometry import is_free

RUN = "20261128-222123-probe-03"
STEPS = int(sys.argv[1]) if len(sys.argv) > 1 else 10_000
MODELS = sys.argv[2].split(",") if len(sys.argv) > 2 else ["iqe", "cones64", "attention256"]
POOL, HELD, BATCH = 60_000, 6_000, 256
BIG = 100.0
HALF_PLANES = 4

root = runs.repository(runs.working_tree())
record = next(found for found in runs.records(root) if found["id"] == runs.known(root, RUN))
config = checks.config_of(record)
environment = world(record["layout"], config.step_length, 0)
maze = maze_params(record["layout"], config.step_length, 0).maze
L = float(environment.step_scale)
low, high = np.asarray(environment.observation_low), np.asarray(environment.observation_high)
positions = runs.experience(root, RUN)["position"][0, :, 0].astype(np.float32)
rng = np.random.default_rng(0)
true_chunk = jax.jit(jax.vmap(environment.true_steps))


def pairs(count):
    s = positions[rng.integers(0, len(positions), count)]
    g = positions[rng.integers(0, len(positions), count)]
    t = np.concatenate([np.asarray(true_chunk(jnp.asarray(s[k:k + 4096]), jnp.asarray(g[k:k + 4096])))
                        for k in range(0, count, 4096)])
    return jnp.asarray(s), jnp.asarray(g), jnp.asarray(t)


started = clock.time()
train_s, train_g, train_t = pairs(POOL)
held_s, held_g, held_t = pairs(HELD)
held_e = np.linalg.norm(np.asarray(held_s) - np.asarray(held_g), axis=1) / L
print(f"{RUN}: pools {POOL} / {HELD} pairs in {clock.time() - started:.0f} s; true median {float(jnp.median(held_t)):.1f}",
      flush=True)
norm = lambda x: 2 * (x - low[:2]) / (high[:2] - low[:2]) - 1


def safe_norm(x, axis=-1):
    return jnp.sqrt(jnp.sum(x ** 2, axis=axis) + 1e-8)


def mlp_init(key, sizes):
    return networks.init(key, sizes)


def mlp(params, x):
    return networks.apply(params, x)


# --- models: (init(key) -> params, time(params, s, g, anneal in [0, 1]) -> steps, learning rate)
def iqe():
    asked = time_to_goal.distance(config, environment)
    sizes = [time_to_goal.encoder_inputs(config, environment), *config.hidden, config.components * config.dimensions]
    return (lambda key: networks.init(key, sizes)), (lambda p, s, g, a: asked.pair(p, s, g)), config.learning_rate


def cones(k):
    def init(key):
        keys = jax.random.split(key, 6)
        apexes = jnp.asarray(positions[rng.integers(0, len(positions), k)])
        normals = jax.random.normal(keys[0], (k, HALF_PLANES, 2))
        normals = normals / jnp.linalg.norm(normals, axis=-1, keepdims=True)
        offsets = jnp.einsum("khd,kd->kh", normals, apexes) - 3.0  # half-planes that hold the apex, 3 units back
        return {"apexes": apexes, "normals": normals, "offsets": offsets,
                "goal": mlp_init(keys[1], [2, 256, 256, k]), "direct": mlp_init(keys[2], [4, 128, 128, 1])}

    def time(p, s, g, anneal):
        beta = 2.0 * 16.0 ** anneal          # half-plane sharpness, per unit
        tau = 1.0 * 0.05 ** anneal           # softmin temperature, steps
        normals = p["normals"] / safe_norm(p["normals"])[..., None]
        gate = jnp.prod(jax.nn.sigmoid(beta * (jnp.einsum("khd,d->kh", normals, s) - p["offsets"])), axis=-1)
        cone = safe_norm(s - p["apexes"]) / L
        offset = jax.nn.softplus(mlp(p["goal"], norm(g)))
        direct_gate = jax.nn.sigmoid(mlp(p["direct"], jnp.concatenate([norm(s), norm(g)]))[0])
        terms = jnp.concatenate([cone + offset + (1 - gate) * BIG,
                                 (safe_norm(s - g) / L + (1 - direct_gate) * BIG)[None]])
        return -tau * jax.nn.logsumexp(-terms / tau)

    return init, time, 3e-3


def attention(k):
    def init(key):
        keys = jax.random.split(key, 3)
        centres = jnp.asarray(positions[rng.integers(0, len(positions), k)])
        spacing = (high[0] - low[0]) / np.sqrt(k)
        return {"centres": centres, "chol": jnp.tile(jnp.eye(2) / spacing, (k, 1, 1)), "prior": jnp.zeros(k),
                "goal": mlp_init(keys[0], [2, 256, 256, 3 * k])}

    def time(p, s, g, anneal):
        beta = 16.0 ** anneal
        chol = jnp.tril(p["chol"])
        apart = jnp.einsum("kij,ki->kj", chol, s - p["centres"])
        weights = jax.nn.softmax(beta * (p["prior"] - jnp.sum(apart ** 2, axis=-1)))
        values = mlp(p["goal"], norm(g)).reshape(k, 3)
        return jnp.sum(weights * (values[:, 0] + jnp.sum(values[:, 1:] * (s - p["centres"]), axis=-1)))

    return init, time, 3e-3


def built(name):
    if name == "iqe":
        return iqe()
    if name.startswith("cones"):
        return cones(int(name[5:]))
    return attention(int(name[9:]))


def to_wall(points):
    angles = np.linspace(0, 2 * np.pi, 16, endpoint=False)
    ring = np.stack([np.cos(angles), np.sin(angles)], 1)
    free_at = jax.jit(jax.vmap(lambda q: is_free(maze, q)))
    out = np.full(len(points), np.inf)
    for r in (0.05, 0.1, 0.25, 0.5):
        ask = (points[:, None, :] + r * ring[None]).reshape(-1, 2)
        blocked = ~np.asarray(free_at(jnp.asarray(ask, jnp.float32))).reshape(len(points), -1).all(axis=1)
        out = np.where(np.isinf(out) & blocked, r, out)
    return out


for name in MODELS:
    init, time, rate = built(name)
    params = init(jax.random.PRNGKey(0))
    optimiser = optax.adam(rate)
    state = optimiser.init(params)
    batched = jax.vmap(time, (None, 0, 0, None))

    def loss(params, index, anneal):
        return jnp.mean((batched(params, train_s[index], train_g[index], anneal) - train_t[index]) ** 2)

    @jax.jit
    def stretch(params, state, key, start):
        def one(carry, item):
            params, state = carry
            key, number = item
            index = jax.random.randint(key, (BATCH,), 0, POOL)
            value, gradient = jax.value_and_grad(loss)(params, index, number / STEPS)
            updates, state = optimiser.update(gradient, state)
            return (optax.apply_updates(params, updates), state), value
        count = 1000
        (params, state), values = jax.lax.scan(one, (params, state),
                                               (jax.random.split(key, count), start + jnp.arange(count)))
        return params, state, jnp.mean(values)

    started = clock.time()
    key = jax.random.PRNGKey(1)
    for done in range(0, STEPS, 1000):
        key, sub = jax.random.split(key)
        params, state, train = stretch(params, state, sub, done)
    held = np.asarray(jax.jit(lambda p: jax.lax.map(lambda one: time(p, *one, 1.0), (held_s, held_g), batch_size=500))(params))
    T = np.asarray(held_t)
    walled = (T - held_e) >= 3
    far = (T >= 40) & (T <= 70)
    ops = operations.flops(lambda p, s, g: time(p, s, g, 1.0), params, held_s[0], held_g[0])
    line = (f"{name:13s}: train MSE {float(train):7.3f}, held-out MSE {np.mean((held - T) ** 2):7.3f}; walled pairs "
            f"({walled.sum()}) median |error| / true {np.median(np.abs(held - T)[walled] / T[walled]):.3f}; far ratio "
            f"40-70 ({far.sum()}) {np.median(held[far] / T[far]):.3f}; operations per call {ops:.3g}; "
            f"{clock.time() - started:.0f} s")
    if name.startswith("attention"):
        keys = np.asarray(params["centres"])
        line += (f"; keys within 0.25 of a wall {np.mean(to_wall(keys) <= 0.25):.2%} (stored positions "
                 f"{np.mean(to_wall(positions[rng.integers(0, len(positions), 2000)]) <= 0.25):.2%})")
    print(line, flush=True)
