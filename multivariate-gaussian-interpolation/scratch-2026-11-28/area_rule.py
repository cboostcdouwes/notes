"""The agent's own rule for the time to an area, without the truth, on random-walk experience of the Dubins car; then
the probes of `region_probe`. A goal is an area: every pose whose position is within RHO of a centre. The rule is
`rl_rule`'s with what an area changes:

- hindsight: a state reached later is in every area around it, so the goal is an area whose centre is drawn within
  RHO of that state, and the time to it is at most the steps until then;
- the agent can check the condition on an observation, so the time is 0 inside the area, in the consistency target
  and when acting;
- consistency through the step: outside the area, d(s, area) = 1 + the least d after a tried step;
- push-up of d for the hindsight area and for another state's area, outside them only.

The step model is the true step, so only the time's network and rule are tested.

Usage: python area_rule.py VARIANT RHO [ETA] [STEPS]    (ETA must be pi: areas only)
"""
import os
import sys
import time

import jax
import jax.numpy as jnp
import optax

import dubins_probe as probe
import region_probe as region
from dubins_probe import PI, STEP, VARIANTS
from gcrl.car import ARENA, decode, encode
from region_probe import RHO
from rl_rule import ACTIONS, CONSISTENCY, DISCOUNT, LENGTH, LONGEST, PUSH, TARGET_LENGTHS, TRAJECTORIES, experience

TIGHT = os.environ.get("RULE_FIRST") == "1"  # the hindsight bound from the trajectory's first step inside the area
WINDOW = 64
SEED = int(os.environ.get("RULE_SEED", "0"))  # of the network, the experience and the batches


def inside(o, centre):
    apart = (decode(centre)[0] - decode(o)[0] + ARENA / 2) % ARENA - ARENA / 2
    return jnp.linalg.norm(apart) <= RHO


def area(key, o):
    """An area the pose is in, as the network sees a goal: its centre's observation, heading 0."""
    a, b = jax.random.split(key)
    radius, angle = RHO * jnp.sqrt(jax.random.uniform(a)), jax.random.uniform(b, maxval=2 * PI)
    return encode(decode(o)[0] + radius * jnp.stack([jnp.cos(angle), jnp.sin(angle)]), 0.0)


def fit(variant, steps):
    (init, time_fn, _), n_in = VARIANTS[variant]()
    params = init(jax.random.PRNGKey(SEED), n_in)
    paths = experience(jax.random.PRNGKey(5 + 100 * SEED))
    opt = optax.adam(optax.cosine_decay_schedule(1e-3, steps, 0.05))
    state = opt.init(params)
    d = lambda p, o, g: time_fn(p, o, g)

    def loss(params, key):
        k = jax.random.split(key, 6)
        which = jax.random.randint(k[0], (256,), 0, TRAJECTORIES)
        at = jax.random.randint(k[1], (256,), 0, LENGTH)
        ahead = jnp.minimum(jax.random.geometric(k[2], 1 - DISCOUNT, (256,)), LENGTH - at)
        if TIGHT:
            ahead = jnp.minimum(ahead, WINDOW)
        s = paths[which, at]
        c = jax.vmap(area)(jax.random.split(k[5], 256), paths[which, at + ahead])
        far = c[jax.random.permutation(k[3], 256)]
        if TIGHT:  # the first of the next WINDOW states that is inside the area
            later = paths[which[:, None], jnp.minimum(at[:, None] + 1 + jnp.arange(WINDOW), LENGTH)]
            entered = jax.vmap(lambda xs, goal: jax.vmap(lambda x: inside(x, goal))(xs))(later, c)
            ahead = jnp.minimum(ahead, jnp.where(jnp.any(entered, axis=1), jnp.argmax(entered, axis=1) + 1, ahead))
        turn = jax.random.uniform(k[4], (256,), maxval=2 * PI)
        angles = turn[:, None] + jnp.arange(ACTIONS) * 2 * PI / ACTIONS
        tried = jnp.stack([jnp.cos(angles), jnp.sin(angles)], -1)
        tried = jnp.concatenate([tried * length for length in TARGET_LENGTHS], axis=1)
        value = lambda o, goal: jnp.where(inside(o, goal), 0.0, d(params, o, goal))

        def target(o, goal, actions):
            nexts = jax.vmap(lambda a: STEP(o, a))(actions)
            onward = jnp.minimum(1.0 + jnp.min(jax.vmap(lambda x: value(x, goal))(nexts)), LONGEST)
            return jnp.where(inside(o, goal), 0.0, onward)

        near_t = jax.lax.stop_gradient(jax.vmap(target)(s, c, tried))
        far_t = jax.lax.stop_gradient(jax.vmap(target)(s, far, tried))
        near = jax.vmap(lambda a, b: d(params, a, b))(s, c)
        far_d = jax.vmap(lambda a, b: d(params, a, b))(s, far)
        bounds = jax.nn.relu(near - ahead) ** 2
        pushed = (jnp.where(jax.vmap(inside)(s, c), 0.0, jnp.minimum(near, LONGEST))
                  + jnp.where(jax.vmap(inside)(s, far), 0.0, jnp.minimum(far_d, LONGEST)))
        consistent = (near - near_t) ** 2 + (far_d - far_t) ** 2
        return jnp.mean(bounds - PUSH * pushed + CONSISTENCY * consistent)

    @jax.jit
    def update(params, state, key):
        value, grads = jax.value_and_grad(loss)(params, key)
        updates, state = opt.update(grads, state, params)
        return optax.apply_updates(params, updates), state, value

    keys = jax.random.split(jax.random.PRNGKey(1 + 100 * SEED), steps)
    t0 = time.time()
    for i in range(steps):
        params, state, value = update(params, state, keys[i])
        if (i + 1) % max(steps // 4, 1) == 0:
            print(f"  step {i + 1}: loss {float(value):.3f} ({time.time() - t0:.0f} s)", flush=True)

    def learned(o, g):
        centre = encode(decode(g)[0], 0.0)
        return jnp.where(inside(o, centre), 0.0, time_fn(params, o, centre))
    return learned


if __name__ == "__main__":
    variant = sys.argv[1]
    steps = int(sys.argv[4]) if len(sys.argv) > 4 else 10000
    fn = fit(variant, steps)
    r_all, r_near = probe.regret(fn, region.regret_data(jax.random.PRNGKey(7)))
    for moving in (False, True):
        probe.MOVING = moving
        J, J_record, within, inside_share = region.acting(fn)
        print(f"rule {variant} rho {RHO} {steps}{' forward only' if moving else ''}: regret {r_all:.3f} (within 6 steps "
              f"{r_near:.3f}), J {J:.3f}, J^record {J_record:.3f}, within reach {within:.2f}, inside {inside_share:.2f}",
              flush=True)
