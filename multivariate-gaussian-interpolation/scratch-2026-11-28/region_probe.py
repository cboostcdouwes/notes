"""Does a goal with an extent make the Dubins time learnable? A goal here is a region: every pose whose position is
within RHO (arena units) of the goal's and whose heading is within ETA (radians) of the goal's; ETA = pi is an area,
any heading. The true time to it is the least true time to a pose of the region, over poses sampled on it, and 0
inside. A network is fitted to that time and judged as in `dubins_probe`, with the cost of scoring the time to the
region as well.

Usage: python region_probe.py VARIANT RHO [ETA] [STEPS]     (VARIANT "truth" acts on the true time)
"""
import os
import sys
import time

import jax
import jax.numpy as jnp
import numpy as np

import dubins_probe as probe
from dubins_probe import CONFIG, ENV, PI, STEP, candidates, poses
from gcrl import evaluation, networks, time_to_goal
from gcrl.car import ARENA, BEST_SPEEDS, BEST_STEERINGS, decode, drive, encode, path_length, wrapped
from gcrl.environment import world

RHO = float(sys.argv[2])
ETA = float(sys.argv[3]) if len(sys.argv) > 3 else PI
LENGTH = float(ENV.reach)
AREA = ETA >= PI - 1e-6


def samples():
    """(offsets of the position, turns of the heading) of the region's sampled poses: an area is entered at its
    edge, a pose within tolerances possibly inside it with the heading at its limit."""
    rings = [(1.0, 32)] if AREA else [(1.0, 24), (2 / 3, 16), (1 / 3, 8), (0.0, 1)]
    offsets = np.concatenate([RHO * share * np.stack([np.cos(a), np.sin(a)], -1)
                              for share, count in rings for a in [np.arange(count) * 2 * np.pi / count]])
    turns = np.arange(16) * 2 * np.pi / 16 if AREA else np.linspace(-ETA, ETA, 7)
    return (jnp.asarray(np.repeat(offsets, len(turns), axis=0), dtype=jnp.float32),
            jnp.asarray(np.tile(turns, len(offsets)), dtype=jnp.float32))


OFFSETS, TURNS = samples()


EXACT = world("dubins", LENGTH, 0, goal_map="position").goal if AREA and RHO > 0 else None  # the package's areas


def region_steps(o, g):
    if RHO == 0 and ETA == 0:
        return probe.TRUE(o, g)
    if EXACT is not None and os.environ.get("PROBE_SAMPLED") != "1":
        # the exact way into the area: the least over sampled poses of its edge misses the point straight ahead
        return EXACT.true_steps(o, jnp.append(g[:4], RHO))
    (p, h), (q, k) = decode(o), decode(g)
    apart = (q - p + ARENA / 2) % ARENA - ARENA / 2
    inside = (jnp.linalg.norm(apart) <= RHO) & (jnp.abs(wrapped(k - h)) <= ETA)
    times = jax.vmap(lambda offset, turn: path_length(p, h, q + offset, k + turn, False))(OFFSETS, TURNS)
    return jnp.where(inside, 0.0, jnp.min(times)) / LENGTH


def iqe2(sizes, components, dims):
    """The interval quasimetric between an embedding of the state and one of the goal by an encoder of its own: a
    region is not a state, so nothing sets d to 0 from a state to itself."""
    def init(key, n_in):
        a, b = jax.random.split(key)
        return {"s": networks.init(a, [n_in, *sizes, components * dims]),
                "g": networks.init(b, [n_in, *sizes, components * dims])}

    def time_fn(params, o, g):
        return time_to_goal.between(networks.apply(params["s"], o).reshape(components, dims),
                                    networks.apply(params["g"], g).reshape(components, dims))
    return init, time_fn, None


probe.VARIANTS["iqe2"] = lambda: (iqe2([400, 300], 16, 8), 6)
probe.VARIANTS["iqe2-wide"] = lambda: (iqe2([1024, 1024], 32, 16), 6)
probe.TARGET = region_steps


@jax.jit
def regret_data(key):
    s, g = poses(jax.random.fold_in(key, 0), 2048), poses(jax.random.fold_in(key, 1), 2048)
    # half the goals near the state, where the time's form is in question
    near = jax.vmap(lambda o, k: encode(*(lambda p, h: (p + jax.random.normal(k, (2,)) * 1.5,
                                                         h + jax.random.normal(jax.random.fold_in(k, 1))))(*decode(o))))(
        s[:1024], jax.random.split(jax.random.fold_in(key, 2), 1024))
    g = g.at[:1024].set(near)
    after = jax.vmap(lambda o, goal: jax.vmap(lambda a: STEP(o, a))(candidates(o, goal)))(s, g)
    true_after = jax.lax.map(lambda t: jax.vmap(lambda o: region_steps(o, t[1]))(t[0]), (after, g), batch_size=16)
    return s, g, after, true_after


def acting(time_fn):
    speeds = jnp.linspace(0.0, 1.0, BEST_SPEEDS)
    grid = jnp.stack(jnp.meshgrid(speeds, jnp.linspace(-1.0, 1.0, BEST_STEERINGS), indexing="ij"), -1).reshape(-1, 2)
    cost = lambda state, goal: region_steps(encode(state.position, state.heading), goal) * LENGTH

    def best_cost(state, goal, now):
        after = lambda control: region_steps(encode(*drive(state.position, state.heading, control[0], control[1],
                                                           LENGTH)), goal) * LENGTH
        return jnp.minimum(jnp.min(jax.lax.map(after, grid, batch_size=17)), now)

    env = ENV._replace(cost=cost, best_cost=best_cost)
    starts, goals = evaluation.tasks(CONFIG, ENV)
    keys = jax.vmap(lambda key: jax.random.fold_in(key, 1))(evaluation.task_keys(CONFIG))

    def act(observation, goal):
        weighed = candidates(observation, goal)
        after = jax.vmap(lambda a: STEP(observation, a))(weighed)
        return weighed[jnp.argmin(jax.vmap(lambda o: time_fn(o, goal))(after))]

    def one_run(start, goal, key):
        states = evaluation.rollout(env, act, start, goal, key, CONFIG.horizon)
        J, J_record = evaluation.run_scores(env, start, goal, states)
        after = jax.lax.map(lambda s: cost(s, goal), states, batch_size=8) / LENGTH
        first = cost(start, goal) / LENGTH
        positions = jnp.concatenate([start.position[None], states.position])
        outside = jnp.concatenate([first[None], after[:-1]]) > 0.0
        still = (jnp.linalg.norm(positions[1:] - positions[:-1], axis=-1) < 1e-4) & outside
        return (J, J_record, jnp.any(after <= 1.0).astype(float), jnp.any(after <= 0.0).astype(float), jnp.min(after),
                first, jnp.sum(still) / jnp.maximum(jnp.sum(outside), 1), after[-1])

    per = jax.jit(lambda: jax.lax.map(lambda t: one_run(*t), (starts, goals, keys)))()
    print(f"  closest approach median {float(jnp.median(per[4])):.2f} steps, starts a median of "
          f"{float(jnp.median(per[5])):.1f} steps away, {float(jnp.mean(per[5] <= 0.0)):.2f} of them inside; stood still {float(jnp.mean(per[6])):.2f} of the steps "
          f"outside; runs ending outside are a median of {float(jnp.median(per[7][per[7] > 0])) if bool(jnp.any(per[7] > 0)) else 0.0:.1f} "
          f"steps away", flush=True)
    return [float(jnp.mean(x)) for x in per[:4]]


if __name__ == "__main__":
    variant = sys.argv[1]
    steps = int(sys.argv[4]) if len(sys.argv) > 4 else 5000
    t0 = time.time()
    data = regret_data(jax.random.PRNGKey(7))
    truth = np.asarray(data[3])
    print(f"region rho {RHO} eta {ETA:.2f}: {len(TURNS)} poses sampled; true time after a step: mean "
          f"{truth.mean():.2f}, zero in {np.mean(truth <= 0):.2f} ({time.time() - t0:.0f} s)", flush=True)
    fn = region_steps if variant == "truth" else probe.fit(variant, steps)
    r_all, r_near = probe.regret(fn, data)
    J, J_record, within, inside = acting(fn)
    print(f"{variant} rho {RHO} eta {ETA:.2f} {steps}: regret {r_all:.3f} (within 6 steps {r_near:.3f}), J {J:.3f}, "
          f"J^record {J_record:.3f}, within reach {within:.2f}, inside {inside:.2f} ({time.time() - t0:.0f} s)", flush=True)
