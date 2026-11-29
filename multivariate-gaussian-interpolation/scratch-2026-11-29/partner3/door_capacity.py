"""K6, offline: can the agent's time-to-goal network hold the one-way door's time?

As `time_capacity_03.py` (the lead's, card I5), on the door run `one-way-door-now`: a fresh encoder of the run's shape
fitted straight to the door's true time (`door.distance` over the step length) on uniform pairs, and on half uniform,
half near pairs (goals within 5 true steps); scored by search with the door's true step and with the run's learned
step, 50 evaluation runs; held-out errors also on the pairs the door lengthens by more than 2 steps.
"""
import sys
import time as clock

import gcrl  # noqa: F401  before JAX: no preallocation of the GPU, repeatable kernels

import jax
import jax.numpy as jnp
import numpy as np
import optax

from gcrl import checks, evaluation, networks, runs, step_model, time_to_goal
from gcrl.actions import searcher
from gcrl.environment import maze_params, world
from gcrl.training import environment_of
from gcrl_maze import door
from gcrl_maze.geometry import geodesic
from gcrl_maze.geometry import is_free

PLAIN = len(sys.argv) > 2 and sys.argv[2] == "plain"  # the plain maze's probe and truths instead, for comparison
RUN = "20261128-222122-probe-plain" if PLAIN else "20261128-231918-one-way-door-now"
STEPS = int(sys.argv[1]) if len(sys.argv) > 1 else 10_000
LOG_EVERY = 2_000
BATCH = 256
NEAR = 5.0          # true steps: the near half's goals, and the near held-out pairs
CANDIDATES = 16     # tries per near goal
HELD_OUT = 4000

root = runs.repository(runs.working_tree())
record = next(found for found in runs.records(root) if found["id"] == runs.known(root, RUN))
config = checks.config_of(record)
environment = environment_of(record["layout"], config)
params = maze_params(record["layout"], config.step_length, 0)
maze = params.maze
one_way = door.make(maze)
scale = environment.step_scale
pair = time_to_goal.distance(config, environment).pair
true_steps = lambda s, g: door.distance(maze, one_way, s[:2], g[:2]) / params.step_length
if PLAIN:
    true_steps = lambda s, g: geodesic(maze, s[:2], g[:2])[0] / params.step_length
plain_steps = lambda s, g: geodesic(maze, s[:2], g[:2])[0] / params.step_length
print(f"run {RUN}: layout {record['layout']}, hidden {config.hidden}, components {config.components}, "
      f"dimensions {config.dimensions}, fourier {config.time_fourier}, learning rate {config.learning_rate}, "
      f"step length {config.step_length}; {STEPS} gradient steps, batch {BATCH}", flush=True)


def uniform_pairs(key, count):
    first, second = jax.random.split(key)
    draw = jax.vmap(environment.draw_goal)
    return draw(jax.random.split(first, count)), draw(jax.random.split(second, count))


def near_goal(key, state):
    """A goal within `NEAR` true steps of `state`: the first of `CANDIDATES` uniform draws in the disc of NEAR step
    lengths that is free and within NEAR true steps; the state itself if none is (counted)."""
    radius_key, angle_key = jax.random.split(key)
    radius = NEAR * scale * jnp.sqrt(jax.random.uniform(radius_key, (CANDIDATES,)))
    angle = jax.random.uniform(angle_key, (CANDIDATES,), maxval=2 * jnp.pi)
    candidates = state + radius[:, None] * jnp.stack([jnp.cos(angle), jnp.sin(angle)], -1)
    free = jax.vmap(lambda point: is_free(maze, point))(candidates)
    steps = jax.vmap(lambda point: true_steps(state, point))(candidates)
    good = free & (steps <= NEAR)
    return jnp.where(good.any(), candidates[jnp.argmax(good)], state), good.any()


def near_pairs(key, count):
    state_key, goal_key = jax.random.split(key)
    states = jax.vmap(environment.draw_goal)(jax.random.split(state_key, count))
    goals, found = jax.vmap(near_goal)(jax.random.split(goal_key, count), states)
    return states, goals, found


def batch_of(key, near_share):
    near_count = int(BATCH * near_share)
    uniform_key, near_key = jax.random.split(key)
    states, goals = uniform_pairs(uniform_key, BATCH - near_count)
    if near_count:
        near_states, near_goals, _ = near_pairs(near_key, near_count)
        states, goals = jnp.concatenate([states, near_states]), jnp.concatenate([goals, near_goals])
    return states, goals, jax.vmap(true_steps)(states, goals)


learned_times = jax.vmap(pair, (None, 0, 0))


def mse(encoder, states, goals, truth):
    return jnp.mean((learned_times(encoder, states, goals) - truth) ** 2)


# held-out pairs, fixed; drawn and measured in chunks of a batch, to bound the GPU memory the geodesics ask for
CHUNKS = HELD_OUT // BATCH + 1
held_key = jax.random.PRNGKey(12345)
chunked_true = jax.jit(lambda states, goals: jax.lax.map(lambda one: true_steps(*one), (states, goals),
                                                         batch_size=BATCH))
u_states, u_goals = uniform_pairs(held_key, HELD_OUT)
u_true = chunked_true(u_states, u_goals)
u_plain = jax.jit(lambda states, goals: jax.lax.map(lambda one: plain_steps(*one), (states, goals), batch_size=BATCH))(
    u_states, u_goals)
lengthened = u_true > u_plain + 2
print(f"held-out pairs the door lengthens by more than 2 steps: {int(lengthened.sum())}", flush=True)
n_states, n_goals, n_found = (jnp.concatenate(parts)[:HELD_OUT] for parts in zip(*(
    jax.jit(near_pairs, static_argnums=1)(jax.random.fold_in(jax.random.fold_in(held_key, 1), chunk), BATCH)
    for chunk in range(CHUNKS))))
n_true = chunked_true(n_states, n_goals)
print(f"held-out uniform pairs: true steps median {float(jnp.median(u_true)):.1f}, max {float(jnp.max(u_true)):.1f}, "
      f"mean {float(jnp.mean(u_true)):.1f}, finite {bool(jnp.all(jnp.isfinite(u_true)))}; near pairs: found "
      f"{float(jnp.mean(n_found)):.4f}, true steps mean {float(jnp.mean(n_true)):.2f}", flush=True)


@jax.jit
def held_errors_of(encoder):
    chunked = lambda states, goals, truth: jnp.mean((jax.lax.map(lambda one: pair(encoder, *one), (states, goals),
                                                                 batch_size=BATCH) - truth) ** 2)
    own = jax.lax.map(lambda one: pair(encoder, *one), (u_states, u_goals), batch_size=BATCH)
    door_mse = jnp.sum(jnp.where(lengthened, (own - u_true) ** 2, 0.0)) / jnp.maximum(jnp.sum(lengthened), 1)
    return chunked(u_states, u_goals, u_true), chunked(n_states, n_goals, n_true), door_mse


def held_errors(encoder):
    found = tuple(float(value) for value in held_errors_of(encoder))
    print(f"    (door-lengthened pairs: MSE {found[2]:.2f})", flush=True)
    return found[:2]


# scoring, as checks.acting does it
score = evaluation.make_scoring(config, environment)
aim = True
last = lambda name: [(jnp.asarray(weight[-1]), jnp.asarray(bias[-1])) for weight, bias in
                     runs.networks(root, RUN, 0, name)]
stored_encoder, stored_model = last("time_to_goal"), last("model")
predicted = step_model.after(config, environment)
learned_step = lambda state, action: predicted(stored_model, state, action)
true_step = lambda s, a: door.move(maze, one_way, s[:2], a, params.step_length)
if PLAIN:
    true_step = environment.true_step


def time_of(encoder):
    return lambda state, goal: pair(encoder, state, goal)


score_true_step = jax.jit(lambda encoder: score(searcher(time_of(encoder), true_step, scale, toward_goal=aim)))
score_learned_step = jax.jit(lambda encoder: score(searcher(time_of(encoder), learned_step, scale, toward_goal=aim)))
fmt = lambda found: f"J {float(found[0]):.4f}  J^record {float(found[1]):.4f}"

print("\nreferences (64 directions and the straight action, as `gcrl acting`):", flush=True)
print(f"  stored learned time, true step     {fmt(score_true_step(stored_encoder))}   "
      f"held-out MSE uniform {held_errors(stored_encoder)[0]:.2f}, near {held_errors(stored_encoder)[1]:.3f}")
print(f"  stored learned time, learned step  {fmt(score_learned_step(stored_encoder))}")
print(f"  true time, learned step            {fmt(jax.jit(lambda: score(searcher(true_steps, learned_step, scale, toward_goal=aim)))())}")
print(f"  true time, true step (floor)       {fmt(jax.jit(lambda: score(searcher(true_steps, true_step, scale, toward_goal=aim)))())}",
      flush=True)

optimiser = optax.adam(config.learning_rate)


def fit(name, near_share, seed=0):
    sizes = [time_to_goal.encoder_inputs(config, environment), *config.hidden, config.components * config.dimensions]
    encoder = networks.init(jax.random.PRNGKey(seed), sizes)
    state = optimiser.init(encoder)

    def one(carry, key):
        encoder, state = carry
        states, goals, truth = batch_of(key, near_share)
        loss, gradient = jax.value_and_grad(mse)(encoder, states, goals, truth)
        updates, state = optimiser.update(gradient, state)
        return (optax.apply_updates(encoder, updates), state), loss

    @jax.jit
    def stretch(encoder, state, key):
        (encoder, state), losses = jax.lax.scan(one, (encoder, state), jax.random.split(key, LOG_EVERY))
        return encoder, state, jnp.mean(losses)

    print(f"\nfit {name!r} (near share {near_share}):", flush=True)
    key = jax.random.PRNGKey(1000 + seed)
    started = clock.time()
    for done in range(LOG_EVERY, STEPS + 1, LOG_EVERY):
        key, stretch_key = jax.random.split(key)
        encoder, state, train_loss = stretch(encoder, state, stretch_key)
        uniform, near = held_errors(encoder)
        print(f"  step {done:6d}  train MSE {float(train_loss):8.3f}  held-out MSE uniform {uniform:8.3f}  "
              f"near {near:7.3f}  | true step: {fmt(score_true_step(encoder))}   ({clock.time() - started:.0f} s)",
              flush=True)
    return encoder, held_errors(encoder)


fits = {name: fit(name, share) for name, share in (("uniform", 0.0), ("half near", 0.5))}

print("\nsummary (final):", flush=True)
for name, (encoder, (uniform, near)) in fits.items():
    print(f"  fit {name:10s} MSE uniform {uniform:8.3f} near {near:7.3f} | true step {fmt(score_true_step(encoder))} | "
          f"learned step {fmt(score_learned_step(encoder))}", flush=True)

if not PLAIN:
    print("\nthe fitted time from points along the door's middle row to a goal 2 units left of the line, and the truth:")
    middle = (one_way.low + one_way.high) / 2
    goal = jnp.array([one_way.at - 2.0, middle])
    for name, (encoder, _) in fits.items():
        row = []
        for dx in (-0.5, -0.25, -0.1, -0.02, 0.0, 0.02, 0.1, 0.25, 0.5, 1.0, 1.5):
            s = jnp.array([one_way.at + dx, middle])
            row.append(f"{dx:+.2f}: {float(pair(encoder, s, goal)):.1f}/{float(true_steps(s, goal)):.1f}")
        print(f"  fit {name}: " + "  ".join(row), flush=True)
