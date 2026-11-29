"""Card P2-26, offline replay of the time to an area's own training (`time_to_area.make(...).update`) on a run's
recorded experience, as the ring draws its batches (a held step, a goal a geometric number of steps ahead; the store
grows as in the run: gradient step g draws from the first 250 + 5 g + 1 steps). Fresh towers, the run's own stored
step model in the consistency targets, the same data and keys for every variant.

Variants:
    a   as is (4 spread actions in the target)
    b   16 spread actions in the target
    c   as is with the exact step in the target (delay with own actions: the queue read from the observation;
        momentum: its true step)
    d   as is at four times the learning rate; e  b and c together at four times the rate

Scores: learned / true by band of the true time on fixed pairs (the run's own states, areas drawn as evaluation draws
them), against the exact time: for the delay (with own actions) the forced queued moves and then the plain maze's time
into the area; for momentum the value iteration of `momentum_truth.py` (slow: a few dozen areas).

usage: replay_area.py RUN_ID [STEPS] [VARIANTS] [MEMBER]
"""
import dataclasses
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import gcrl  # noqa: F401  before JAX

import jax
import jax.numpy as jnp
import numpy as np

from gcrl import checks, runs, step_model, time_to_area
from gcrl.environment import world
from gcrl.parts import Batch
from gcrl.training import environment_of

RUN = sys.argv[1]
STEPS = int(sys.argv[2]) if len(sys.argv) > 2 else 2_350
VARIANTS = sys.argv[3] if len(sys.argv) > 3 else "abc"
MEMBER = int(sys.argv[4]) if len(sys.argv) > 4 else 0
LOG_EVERY = min(STEPS, 1_175)
BINS = ((1, 3), (3, 6), (6, 10), (10, 20), (20, 60))

root = runs.repository(runs.working_tree())
record = next(found for found in runs.records(root) if found["id"] == runs.known(root, RUN))
config = checks.config_of(record)
environment = environment_of(record["layout"], config)
plain = world(record["layout"], config.step_length, 0, goal_map="position")
delayed = "delay" in config.variant
k = config.own_actions
positions = jnp.asarray(runs.experience(root, RUN)["position"][MEMBER, :, 0])
written_total = positions.shape[0]
capacity = min(config.buffer_steps, config.steps)
with np.load(sorted((runs.tier_folder(root, "large", runs.with_outputs(root, record)) / "networks").glob("*.npz"))[-1]) as arrays:
    stored = runs.networks_from(dict(arrays))
stored_model = [(jnp.asarray(w[MEMBER]), jnp.asarray(b[MEMBER])) for w, b in stored["model"]]
learned = {"step_model": step_model.StepModel(stored_model, None)}
print(f"run {RUN} member {MEMBER}: {written_total} steps, variant {config.variant}, own actions {k}, "
      f"model_consistency {config.model_consistency}; {STEPS} gradient steps", flush=True)


def exact_step(observation, action):
    """The world's own step without randomness, on the learner's observation."""
    if delayed:
        given = observation[-2 * k:].reshape(k, 2)
        position = plain.true_step(observation[:-2 * k], given[0])
        return jnp.concatenate([position, given[1:].reshape(-1), action.astype(observation.dtype)])
    return environment.true_step(observation, action)


def batch_of(key, written):
    def one(sample_key):
        step_key, offset_key = jax.random.split(sample_key)
        age = jax.random.randint(step_key, (), 0, jnp.clip(written, 1, capacity))
        at = written - 1 - age
        ahead = 1 + jnp.floor(jnp.log1p(-jax.random.uniform(offset_key)) / jnp.log(config.discount)).astype(jnp.int32)
        later = at + jnp.minimum(ahead, age)
        return (positions[at], positions[later], (later != at).astype(jnp.float32),
                positions[(at + 1) % capacity], (later - at).astype(jnp.float32))
    states, goals, weights, following, offsets = jax.vmap(one)(jax.random.split(key, config.batch_size))
    return Batch(states, jnp.zeros((config.batch_size, 2)), goals, weights, (following, goals, offsets))


def part_update(**changes):
    used = dataclasses.replace(config, **changes)
    env = environment._replace(true_step=exact_step) if used.exact_step else environment
    part = time_to_area.make(used, env)
    return part.init, lambda state, batch, key: part.update(state, None, batch, key, jnp.asarray(True), learned)[0], \
        time_to_area.asker(used, env)


# ---- fixed pairs and their true times
rng = np.random.default_rng(0)
areas = np.asarray(jax.vmap(environment.goal.draw_task)(jax.random.split(jax.random.PRNGKey(7), 40))[1])
if delayed:
    def true_time(observation, goal):
        position, queue = observation[:2], observation[2:].reshape(k, 2)

        def body(carry, action):
            pos, done, t = carry
            inside = plain.goal.true_steps(pos, goal) <= 0
            return (plain.true_step(pos, action), done | inside, t + jnp.where(done | inside, 0, 1)), None
        (pos, done, t), _ = jax.lax.scan(body, (position, jnp.asarray(False), jnp.asarray(0.0)), queue)
        return jnp.where(done, t, t + plain.goal.true_steps(pos, goal))
    pick = np.asarray(positions)[rng.integers(0, written_total, 6000)]
    goals = areas[rng.integers(0, len(areas), 6000)]
    true = np.asarray(jax.jit(lambda o, g: jax.lax.map(lambda og: true_time(*og), (o, g), batch_size=50))(
        jnp.asarray(pick), jnp.asarray(goals, jnp.float32)))
else:  # momentum: value iteration per area
    import momentum_truth as truth
    picks, goal_list, trues = [], [], []
    for g in areas:
        times = np.asarray(truth.true_time(jnp.asarray(g, jnp.float32)))
        p = np.asarray(positions)[rng.integers(0, written_total, 150)]
        cells = np.asarray(truth.cell_of(jnp.asarray(p[:, :2]), jnp.asarray(p[:, 2:])))
        picks.append(p); goal_list.append(np.repeat(g[None], len(p), 0)); trues.append(times[cells])
    pick, goals, true = np.concatenate(picks), np.concatenate(goal_list), np.concatenate(trues)
ok = np.isfinite(true) & (true > 0)
pick, goals, true = jnp.asarray(pick[ok]), jnp.asarray(goals[ok], jnp.float32), true[ok]
print("fixed pairs per band: " + ", ".join(f"{lo}-{hi}: {int(np.sum((true >= lo) & (true < hi)))}" for lo, hi in BINS),
      flush=True)


def ratios(asker, towers):
    learned_times = np.asarray(jax.jit(jax.vmap(asker(towers)))(pick, goals))
    return "  ".join(f"{lo}-{hi} {np.median((learned_times / true)[(true >= lo) & (true < hi)]):.2f}" for lo, hi in BINS)


stored_towers = {name: [(jnp.asarray(w[MEMBER]), jnp.asarray(b[MEMBER])) for w, b in stored[name]]
                 for name in time_to_area.NAMES}
print(f"the run's own towers: {ratios(time_to_area.asker(config, environment), stored_towers)}", flush=True)

variants = {"a": ("a  as is (4 actions)", {}), "b": ("b  16 actions", {"model_consistency": 16}),
            "c": ("c  as is, exact step", {"exact_step": True}),
            "d": ("d  as is, learning rate x4", {"learning_rate": 4 * config.learning_rate}),
            "e": ("e  16 actions, exact step, learning rate x4",
                  {"model_consistency": 16, "exact_step": True, "learning_rate": 4 * config.learning_rate})}
for letter in VARIANTS:
    name, changes = variants[letter]
    init, update, asker = part_update(**changes)
    state = init(jax.random.PRNGKey(0))

    def one(state, g):
        key = jax.random.fold_in(jax.random.PRNGKey(7), g)
        written = jnp.minimum(written_total, 250 + 5 * g + 1)
        return update(state, batch_of(jax.random.fold_in(key, 0), written), jax.random.fold_in(key, 1)), None

    stretch = jax.jit(lambda state, start: jax.lax.scan(one, state, start + jnp.arange(LOG_EVERY))[0])
    print(f"\nvariant {name}:", flush=True)
    for start in range(0, STEPS, LOG_EVERY):
        state = jax.block_until_ready(stretch(state, start))
        print(f"  step {start + LOG_EVERY:6d}  learned / true {ratios(asker, state.towers)}", flush=True)
