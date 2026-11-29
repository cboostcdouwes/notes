"""The agent's own rule for the time-to-goal (quasimetric RL's push-up and bounds, and consistency through a step
model, `gcrl.time_to_goal`), on random-walk experience of the Dubins car, without the truth; then the probes of
`dubins_probe`. The step model is the true step, so only the time's network and rule are tested.

Usage: python rl_rule.py VARIANT [STEPS]
"""
import sys
import time

import jax
import jax.numpy as jnp
import optax

import dubins_probe as probe
from dubins_probe import ENV, PI, STEP, VARIANTS, poses

TRAJECTORIES, LENGTH = 64, 400
import os
DISCOUNT = float(os.environ.get("RULE_DISCOUNT", "0.98"))
LONGEST = 200.0
PUSH = float(os.environ.get("RULE_PUSH", "0.1"))
CONSISTENCY = float(os.environ.get("RULE_CONSISTENCY", "1.0"))
ACTIONS = int(os.environ.get("RULE_ACTIONS", "4"))
NEIGHBOURS = os.environ.get("RULE_NEIGHBOURS") == "1"
PAST = os.environ.get("RULE_PAST") == "1"
TIGHT = os.environ.get("RULE_TIGHT") == "1"
MODEL_BOUNDS = os.environ.get("RULE_MODEL_BOUNDS") == "1"
ANCHOR = float(os.environ.get("RULE_ANCHOR", "0"))  # weight of d(s, s) = 0
TARGET_LENGTHS = [float(x) for x in os.environ.get("RULE_LENGTHS", "1").split(",")]  # each target action at these


def experience(key):
    starts = poses(key, TRAJECTORIES)
    moves = jax.random.uniform(jax.random.fold_in(key, 1), (TRAJECTORIES, LENGTH, 2), minval=-1.0, maxval=1.0)
    moves = moves / jnp.maximum(1.0, jnp.linalg.norm(moves, axis=-1, keepdims=True))

    def walk(start, actions):
        return jax.lax.scan(lambda o, a: (STEP(o, a), STEP(o, a)), start, actions)[1]
    paths = jax.vmap(walk)(starts, moves)
    return jnp.concatenate([starts[:, None], paths], axis=1)  # (T, L + 1, 6)


def fit(variant, steps):
    (init, time_fn, _), n_in = VARIANTS[variant]()
    params = init(jax.random.PRNGKey(0), n_in)
    paths = experience(jax.random.PRNGKey(5))
    flat = paths.reshape(-1, paths.shape[-1])
    opt = optax.adam(optax.cosine_decay_schedule(1e-3, steps, 0.05))
    state = opt.init(params)
    d = lambda p, o, g: time_fn(p, o, g)

    def loss(params, key):
        k = jax.random.split(key, 5)
        which = jax.random.randint(k[0], (256,), 0, TRAJECTORIES)
        at = jax.random.randint(k[1], (256,), 0, LENGTH)
        ahead = jnp.minimum(jax.random.geometric(k[2], 1 - DISCOUNT, (256,)), LENGTH - at)
        s, s1, g = paths[which, at], paths[which, at + 1], paths[which, at + ahead]
        far = g[jax.random.permutation(k[3], 256)]
        if NEIGHBOURS:  # half the other goals are kept states near the state in observation space, any trajectory
            pool = flat[jax.random.randint(jax.random.fold_in(key, 12), (4096,), 0, flat.shape[0])]
            gap = jnp.sum((s[:128, None] - pool[None]) ** 2, axis=-1)
            rank = jax.random.randint(jax.random.fold_in(key, 13), (128,), 1, 9)
            order = jnp.argsort(gap, axis=1)
            far = far.at[:128].set(pool[jnp.take_along_axis(order, rank[:, None], axis=1)[:, 0]])
        if PAST:  # half the pushed-up goals are the state's own past: near in space, for a car often far in time
            back = jnp.maximum(at - jax.random.randint(jax.random.fold_in(key, 11), (256,), 1, 21), 0)
            far = far.at[:128].set(paths[which[:128], back[:128]])
        turn = jax.random.uniform(k[4], (256,), maxval=2 * PI)
        angles = turn[:, None] + jnp.arange(ACTIONS) * 2 * PI / ACTIONS
        tried = jnp.stack([jnp.cos(angles), jnp.sin(angles)], -1)  # (256, ACTIONS, 2)
        tried = jnp.concatenate([tried * length for length in TARGET_LENGTHS], axis=1)

        def target(o, goal, actions):
            nexts = jax.vmap(lambda a: STEP(o, a))(actions)
            return jnp.minimum(1.0 + jnp.min(jax.vmap(lambda x: d(params, x, goal))(nexts)), LONGEST)

        near_t = jax.lax.stop_gradient(jax.vmap(target)(s, g, tried))
        far_t = jax.lax.stop_gradient(jax.vmap(target)(s, far, tried))
        one = jax.vmap(lambda a, b: d(params, a, b))(s, s1)
        near = jax.vmap(lambda a, b: d(params, a, b))(s, g)
        far_d = jax.vmap(lambda a, b: d(params, a, b))(s, far)
        if TIGHT:  # oracle: the hindsight bound as tight as a shortest path
            ahead = jax.vmap(probe.TRUE)(s, g)
        bounds = jax.nn.relu(one - 1.0) ** 2 + jax.nn.relu(near - ahead) ** 2
        if MODEL_BOUNDS:  # through the step model: every tried action's landing is within its length
            landed = jax.vmap(lambda o, actions: jax.vmap(lambda a: STEP(o, a))(actions))(s, tried)
            reach = jax.vmap(lambda o, xs: jax.vmap(lambda x: d(params, o, x))(xs))(s, landed)
            lengths = jnp.minimum(1.0, jnp.linalg.norm(tried, axis=-1))
            bounds = bounds + jnp.mean(jax.nn.relu(reach - lengths) ** 2, axis=1)
            # goals a few random tried steps ahead through the model, within that many steps
            count = jax.random.randint(jax.random.fold_in(key, 9), (256,), 1, 9)
            moves = tried[:, jax.random.randint(jax.random.fold_in(key, 10), (8,), 0, tried.shape[1])]
            ahead_g = jax.vmap(lambda o, n, ms: jax.lax.fori_loop(0, n, lambda i, x: STEP(x, ms[i]), o))(s, count, moves)
            d_ahead = jax.vmap(lambda a, b: d(params, a, b))(s, ahead_g)
            ahead_t = jax.lax.stop_gradient(jax.vmap(target)(s, ahead_g, tried))
            bounds = bounds + jax.nn.relu(d_ahead - count) ** 2 + CONSISTENCY * (d_ahead - ahead_t) ** 2
        pushed = jnp.minimum(near, LONGEST) + jnp.minimum(far_d, LONGEST)
        consistent = (near - near_t) ** 2 + (far_d - far_t) ** 2
        anchored = jax.vmap(lambda a: d(params, a, a))(s) ** 2 if ANCHOR else 0.0
        return jnp.mean(bounds - PUSH * pushed + CONSISTENCY * consistent + ANCHOR * anchored)

    @jax.jit
    def update(params, state, key):
        value, grads = jax.value_and_grad(loss)(params, key)
        updates, state = opt.update(grads, state, params)
        return optax.apply_updates(params, updates), state, value

    keys = jax.random.split(jax.random.PRNGKey(1), steps)
    t0 = time.time()
    for i in range(steps):
        params, state, value = update(params, state, keys[i])
        if (i + 1) % max(steps // 4, 1) == 0:
            print(f"  step {i + 1}: loss {float(value):.3f} ({time.time() - t0:.0f} s)", flush=True)
    return lambda o, g: time_fn(params, o, g)


if __name__ == "__main__":
    variant = sys.argv[1]
    steps = int(sys.argv[2]) if len(sys.argv) > 2 else 10000
    fn = fit(variant, steps)
    data = probe.regret_data(jax.random.PRNGKey(7))
    r_all, r_near = probe.regret(fn, data)
    J, J_record, arrived = probe.acting(fn)
    print(f"rule {variant} {steps}: regret {r_all:.3f} (within 6 steps {r_near:.3f}), J {J:.3f}, "
          f"J^record {J_record:.3f}, arrived {arrived:.2f}", flush=True)
