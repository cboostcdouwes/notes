"""Cheap probes of time-to-goal networks on the Dubins car, seed 0.

A network is fitted to the true time (steps) on fresh uniform pose pairs, then judged two ways:
- regret: from random (state, goal), of the 16 actions search weighs, the true time after the one the network picks
  less the best one's, in steps (0 is perfect);
- acting: search with the network and the true step over the 100 evaluation runs: J, J^record, share arriving.

Usage: python dubins_probe.py VARIANT [STEPS]
"""
import sys
import time
import os

import jax
import jax.numpy as jnp
import numpy as np
import optax

from gcrl import actions, evaluation, networks, time_to_goal
from gcrl.car import ARENA, PI, decode, encode
from gcrl.config import Config
from gcrl.environment import world

ENV = world(os.environ.get("PROBE_WORLD", "dubins"), 0.5, 0)
CONFIG = Config(horizon=40, eval_runs=100)
DIRECTIONS = 16
TRUE = ENV.true_steps


def torus_steps(o, g):
    """Control target: the wrapped straight-line distance on the arena, in steps, ignoring the heading."""
    d = (decode(g)[0] - decode(o)[0] + ARENA / 2) % ARENA - ARENA / 2
    return jnp.linalg.norm(d) / 0.5
STEP = ENV.true_step


def poses(key, n):
    a, b = jax.random.split(key)
    return jax.vmap(encode)(jax.random.uniform(a, (n, 2), maxval=ARENA), jax.random.uniform(b, (n,), minval=-PI, maxval=PI))


import os
MOVING = os.environ.get("PROBE_MOVING") == "1"  # diagnosis: only actions that drive forward
TARGET = torus_steps if os.environ.get("PROBE_TARGET") == "torus" else TRUE
LENGTHS = [float(x) for x in os.environ.get("PROBE_LENGTHS", "1").split(",")]  # each direction at these lengths


def candidates(observation, goal):
    if MOVING:
        angles = jnp.linspace(-PI / 2, PI / 2, DIRECTIONS + 2)[1:-1]
        return jnp.stack([jnp.cos(angles), jnp.sin(angles)], axis=-1)
    full = actions.candidates(observation, goal, ENV.step_scale, DIRECTIONS, toward_goal=False)
    return jnp.concatenate([full * length for length in LENGTHS])


@jax.jit
def regret_data(key):
    s, g = poses(jax.random.fold_in(key, 0), 4096), poses(jax.random.fold_in(key, 1), 4096)
    after = jax.vmap(lambda o, goal: jax.vmap(lambda a: STEP(o, a))(candidates(o, goal)))(s, g)  # (n, 16, 6)
    true_after = jax.vmap(lambda nexts, goal: jax.vmap(lambda o: TRUE(o, goal))(nexts))(after, g)
    return s, g, after, true_after


def regret(time_fn, data):
    s, g, after, true_after = data
    fitted = jax.jit(jax.vmap(lambda nexts, goal: jax.vmap(lambda o: time_fn(o, goal))(nexts)))(after, g)
    error = np.abs(np.asarray(fitted - true_after)).ravel()
    truth = np.asarray(true_after).ravel()
    print("  fit error by true time: " + ", ".join(
        f"{low}-{high}: {error[(truth >= low) & (truth < high)].mean():.2f}" for low, high in
        ((0, 3), (3, 6), (6, 12), (12, 99))), flush=True)
    f, t = np.asarray(fitted), np.asarray(true_after)
    f, t = f - f.mean(axis=1, keepdims=True), t - t.mean(axis=1, keepdims=True)
    close = np.asarray(true_after.min(axis=1)) < 6.0
    corr = lambda m: float(np.sum(f[m] * t[m]) / np.sqrt(np.sum(f[m] ** 2) * np.sum(t[m] ** 2)))
    print(f"  within-state correlation of fitted and true differences: all {corr(slice(None)):.2f}, "
          f"within 6 steps {corr(close):.2f}; spread of fitted / true differences near "
          f"{float(np.std(f[close]) / np.std(t[close])):.2f}", flush=True)
    chosen = jnp.take_along_axis(true_after, jnp.argmin(fitted, axis=1)[:, None], axis=1)[:, 0]
    r = chosen - true_after.min(axis=1)
    near = true_after.min(axis=1) < 6.0
    return float(r.mean()), float(r[near].mean())


def acting(time_fn):
    starts, goals = evaluation.tasks(CONFIG, ENV)
    keys = jax.vmap(lambda key: jax.random.fold_in(key, 1))(evaluation.task_keys(CONFIG))
    def act(observation, goal):
        weighed = candidates(observation, goal)
        after = jax.vmap(lambda a: STEP(observation, a))(weighed)
        return weighed[jnp.argmin(jax.vmap(lambda o: time_fn(o, goal))(after))]

    def one_run(start, goal, key):
        states = evaluation.rollout(ENV, act, start, goal, key, CONFIG.horizon)
        J, J_record = evaluation.run_scores(ENV, start, goal, states)
        after = jax.vmap(lambda s: ENV.cost(s, goal))(states) / ENV.reach
        before = jnp.concatenate([ENV.cost(start, goal)[None] / ENV.reach, after[:-1]])
        jumps = after - before > 2.0  # a step that turned a near approach into a long way round
        positions = jnp.concatenate([start.position[None], states.position])
        stood = jnp.mean(jnp.linalg.norm(positions[1:] - positions[:-1], axis=-1) < 1e-4)
        return (J, J_record, jnp.any(after <= 1.0).astype(float), jnp.sum(jumps).astype(float),
                jnp.where(jumps, before, jnp.nan), jnp.min(after), stood)

    per = jax.jit(lambda: jax.lax.map(lambda t: one_run(*t), (starts, goals, keys), batch_size=50))()
    jumped_from = np.asarray(per[4]).ravel()
    jumped_from = jumped_from[~np.isnan(jumped_from)]
    print(f"  jumps per run {float(jnp.mean(per[3])):.2f}, true time before a jump: median "
          f"{np.median(jumped_from) if len(jumped_from) else float('nan'):.2f}, closest approach median "
          f"{float(jnp.median(per[5])):.2f} steps, stood still {float(jnp.mean(per[6])):.2f} of the steps", flush=True)
    return [float(jnp.mean(x)) for x in per[:3]]


# ---------------------------------------------------------------- networks

def iqe(sizes, components, dims, features=None):
    feats = features or (lambda o: o)

    def init(key, n_in):
        return networks.init(key, [n_in, *sizes, components * dims])

    def time_fn(params, o, g):
        e = lambda x: networks.apply(params, feats(x)).reshape(components, dims)
        return time_to_goal.between(e(o), e(g))
    return init, time_fn, feats


def mlp_pair(sizes, features):
    def init(key, n_in):
        return networks.init(key, [n_in, *sizes, 1])

    def time_fn(params, o, g):
        return jax.nn.softplus(networks.apply(params, features(o, g))[0]) * 10.0
    return init, time_fn, features


def towers(sizes, width, head):
    """An encoder for the state and one for the goal, each read once per observation, and a small head over both
    embeddings and their product: a pair costs only the head."""
    def init(key, n_in):
        a, b, c = jax.random.split(key, 3)
        return {"s": networks.init(a, [n_in, *sizes, width]), "g": networks.init(b, [n_in, *sizes, width]),
                "head": networks.init(c, [3 * width, *head, 1])}

    def time_fn(params, o, g):
        x, y = networks.apply(params["s"], o), networks.apply(params["g"], g)
        return jax.nn.softplus(networks.apply(params["head"], jnp.concatenate([x, y, x * y]))[0]) * 10.0
    return init, time_fn, None


def diffhead(sizes, width, head):
    """d(s, g) = h(phi(s) - phi(g), phi(g)) - h(0, phi(g)): zero from a state to itself by construction, otherwise
    free; phi once per observation, a pair costs the head twice (the second term once per goal)."""
    def init(key, n_in):
        a, b = jax.random.split(key)
        return {"phi": networks.init(a, [n_in, *sizes, width]), "head": networks.init(b, [2 * width, *head, 1])}

    def time_fn(params, o, g):
        x, y = networks.apply(params["phi"], o), networks.apply(params["phi"], g)
        h = lambda delta: networks.apply(params["head"], jnp.concatenate([delta, y]))[0]
        return h(x - y) - h(jnp.zeros_like(y))
    return init, time_fn, None


concat = lambda o, g: jnp.concatenate([o, g])
outer_self = lambda o: jnp.concatenate([o, jnp.outer(o, o).ravel()])  # one state's own products, for an IQE
products = lambda o, g: jnp.concatenate([o, g, jnp.outer(o, g).ravel()])


def relative(o, g):
    (p, h), (q, k) = decode(o), decode(g)
    d = (q - p + ARENA / 2) % ARENA - ARENA / 2
    c, s = jnp.cos(h), jnp.sin(h)
    local = jnp.array([c * d[0] + s * d[1], -s * d[0] + c * d[1]]) / (ARENA / 2)
    return jnp.concatenate([local, jnp.array([jnp.cos(k - h), jnp.sin(k - h)])])


VARIANTS = {
    "iqe": lambda: (iqe([400, 300], 16, 8), 6),
    "iqe-wide": lambda: (iqe([1024, 1024, 1024], 64, 16), 6),
    "iqe-many": lambda: (iqe([400, 300], 64, 8), 6),
    "iqe-outer": lambda: (iqe([400, 300], 16, 8, outer_self), 6 + 36),
    "iqe-outer-wide": lambda: (iqe([1024, 1024], 32, 16, outer_self), 6 + 36),
    "mlp-concat": lambda: (mlp_pair([512, 512, 512], concat), 12),
    "mlp-products": lambda: (mlp_pair([512, 512, 512], products), 12 + 36),
    "mlp-relative": lambda: (mlp_pair([512, 512, 512], relative), 4),
    "towers": lambda: (towers([512, 512], 128, [256, 256]), 6),
    "diffhead": lambda: (diffhead([512, 512], 128, [256, 256]), 6),
    "towers-small": lambda: (towers([256, 256], 64, [128, 128]), 6),
}


def fit(variant, steps, key=jax.random.PRNGKey(0)):
    variant, _, how = variant.partition(":")
    (init, time_fn, _), n_in = VARIANTS[variant]()
    params = init(key, n_in)
    schedule = optax.cosine_decay_schedule(1e-3, steps, 0.05)
    opt = optax.adam(schedule)
    state = opt.init(params)

    def loss(params, key):
        s, g = poses(jax.random.fold_in(key, 0), 1024), poses(jax.random.fold_in(key, 1), 1024)
        # half the goals near the state: a few steps away, where search needs the most precision
        near = jax.vmap(lambda o, k: encode(*(lambda p, h: (p + jax.random.normal(k, (2,)) * 1.5,
                                                             h + jax.random.normal(jax.random.fold_in(k, 1)) * 1.0))(*decode(o))))(
            s[:512], jax.random.split(jax.random.fold_in(key, 2), 512))
        g = g.at[:512].set(near)
        if "traj" in how:  # a third of the goals where a few random forward steps from the state end
            def drive(o, k):
                count = jax.random.randint(k, (), 0, 9)
                moves = jax.random.uniform(jax.random.fold_in(k, 1), (8, 2), minval=jnp.array([0.0, -1.0]),
                                           maxval=jnp.array([1.0, 1.0]))
                return jax.lax.fori_loop(0, count, lambda i, x: STEP(x, moves[i] / jnp.maximum(1.0, jnp.linalg.norm(moves[i]))), o)
            g = g.at[512:853].set(jax.vmap(drive)(s[512:853], jax.random.split(jax.random.fold_in(key, 3), 341)))
        if "only" in how:  # every goal driven forward from its state: the pairs a trajectory gives
            g = jax.vmap(drive)(s, jax.random.split(jax.random.fold_in(key, 4), 1024))
        if "past" in how:  # half the states are driven forward from their goals: the goal is the state's past
            back = jax.vmap(drive)(g[:512], jax.random.split(jax.random.fold_in(key, 5), 512))
            s = s.at[:512].set(back)
        target = jax.vmap(TARGET)(s, g)
        pred = jax.vmap(lambda o, goal: time_fn(params, o, goal))(s, g)
        fit = (jnp.mean((jnp.log1p(pred) - jnp.log1p(target)) ** 2) if "log" in how
               else jnp.mean((pred - target) ** 2))
        if "cons" not in how:
            return fit
        # consistency: d(s, g) = 1 + the least d after a step, through the true step, the target held fixed
        after = jax.vmap(lambda o, goal: jax.vmap(lambda a: STEP(o, a))(candidates(o, goal)))(s, g)
        best = jax.vmap(lambda nexts, goal: jnp.min(jax.vmap(lambda o: time_fn(params, o, goal))(nexts)))(after, g)
        consistent = jnp.mean((pred - jax.lax.stop_gradient(1.0 + best)) ** 2)
        return fit + consistent

    @jax.jit
    def update(params, state, key):
        value, grads = jax.value_and_grad(loss)(params, key)
        updates, state = opt.update(grads, state, params)
        return optax.apply_updates(params, updates), state, value

    keys = jax.random.split(jax.random.PRNGKey(1), steps)
    t0 = time.time()
    for i in range(steps):
        params, state, value = update(params, state, keys[i])
        if (i + 1) % max(steps // 5, 1) == 0:
            print(f"  step {i + 1}: mse {float(value):.3f} ({time.time() - t0:.0f} s)", flush=True)
    return lambda o, g: time_fn(params, o, g)


if __name__ == "__main__":
    variant = sys.argv[1]
    steps = int(sys.argv[2]) if len(sys.argv) > 2 else 5000
    data = regret_data(jax.random.PRNGKey(7))
    if variant == "truth":
        fn = TRUE
    elif variant.startswith("noise"):  # noise-AMPLITUDE-FREQUENCY: the truth plus a smooth error of that size
        _, amplitude, frequency = variant.split("-")
        w = jax.random.normal(jax.random.PRNGKey(3), (64, 12)) * float(frequency)
        b = jax.random.uniform(jax.random.PRNGKey(4), (64,), maxval=2 * PI)
        fn = lambda o, g: TRUE(o, g) + float(amplitude) * jnp.mean(jnp.sin(w @ jnp.concatenate([o, g]) + b)) * 8.0 ** 0.5
    else:
        fn = fit(variant, steps)
    r_all, r_near = regret(fn, data)
    J, J_record, arrived = acting(fn)
    print(f"{variant} {steps}: regret {r_all:.3f} (within 6 steps {r_near:.3f}), J {J:.3f}, J^record {J_record:.3f}, "
          f"arrived {arrived:.2f}", flush=True)
