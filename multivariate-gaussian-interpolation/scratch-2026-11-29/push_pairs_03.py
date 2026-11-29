"""Card I5j, offline: how often do the push-up's pairs (a batch state with another sample's goal, `time_to_goal.make`)
lie close in space with a wall in the way, in a run's stored experience, drawn as the ring store draws its batches
(`experience.ring`: a uniformly held step, a goal a geometric number of steps ahead within what was written, then a
permutation of the batch's goals)? The same for a hard push's pairs: per state, the K batch goals other than its own
with the least learned time, by the network stored at the evaluation at or before the drawing step.

A pair is "in sight" when its true time is within 1.01 of the straight line, "behind a wall" when its true time is at
least 5 steps and at least twice the straight line. Distances in space are in steps of the step length.

    systemd-run --user --scope -p MemoryMax=6G -p MemorySwapMax=0 uv run python <this file> [RUN]
"""
import sys

import gcrl  # noqa: F401  before JAX

import jax
import jax.numpy as jnp
import numpy as np

from gcrl import checks, runs, time_to_goal
from gcrl.environment import world

RUN = sys.argv[1] if len(sys.argv) > 1 else "20261128-222123-probe-03"
BATCHES = 40  # per drawing step
K = 4

root = runs.repository(runs.working_tree())
record = next(found for found in runs.records(root) if found["id"] == runs.known(root, RUN))
config = checks.config_of(record)
environment = world(record["layout"], config.step_length, 0)
scale = float(environment.step_scale)
recorded = runs.experience(root, RUN)
positions = np.asarray(recorded["position"][0, :, 0])
assert not recorded["reset"].any(), "this draws as for one rollout without resets"
stored = runs.networks(root, RUN, 0, "time_to_goal")
evaluated = runs.curves(root, RUN)["steps"]
asked = time_to_goal.distance(config, environment)
embed = jax.jit(jax.vmap(lambda encoder, p: asked.embedding(encoder, p), (None, 0)))
all_pairs = jax.jit(jax.vmap(jax.vmap(time_to_goal.between, (None, 0)), (0, None)))
true = jax.jit(jax.vmap(environment.true_steps))
rng = np.random.default_rng(0)
capacity = min(config.buffer_steps, config.steps)


def draw(written):
    age = rng.integers(0, min(written, capacity), config.batch_size)
    at = written - 1 - age
    ahead = 1 + np.floor(np.log1p(-rng.uniform(size=config.batch_size)) / np.log(config.discount)).astype(int)
    later = at + np.minimum(ahead, age)
    return at, later, later != at


def shares(states, goals):
    states, goals = np.asarray(states), np.asarray(goals)
    T = np.asarray(true(jnp.asarray(states), jnp.asarray(goals)))
    E = np.linalg.norm(states - goals, axis=-1) / scale
    behind = (T >= 5) & (T >= 2 * E)
    out = {"n": len(T), "within 1, not in sight": np.mean((E <= 1) & (T > 1.01 * E)),
           "within 1, behind a wall": np.mean((E <= 1) & behind)}
    for limit in (2, 3, 4, 6):
        out[f"within {limit}, behind a wall"] = np.mean((E <= limit) & behind)
    out["behind a wall, any distance"] = np.mean(behind)
    out["space median"], out["true median"] = np.median(E), np.median(T)
    return out


print(f"run {RUN}: {len(positions)} steps; batch {config.batch_size}, {BATCHES} batches per drawing step; K = {K}")
for written in evaluated[2:]:
    index = max(i for i, step in enumerate(evaluated) if step <= written)
    encoder = [(jnp.asarray(w[index]), jnp.asarray(b[index])) for w, b in stored]
    push_s, push_g, hard_s, hard_g, hard_d, hard_rank_wall = [], [], [], [], [], []
    for _ in range(BATCHES):
        at, later, valid = draw(written)
        states, goals = positions[at], positions[later]
        other = rng.permutation(config.batch_size)
        keep = valid
        push_s.append(states[keep]), push_g.append(goals[other][keep])
        d = np.array(all_pairs(embed(encoder, jnp.asarray(states)), embed(encoder, jnp.asarray(goals))))
        d[np.arange(len(d)), np.arange(len(d))] = np.inf  # not the state's own goal
        d[:, ~valid] = np.inf
        nearest = np.argsort(d, axis=1)[:, :K]
        rows = np.repeat(np.arange(len(d)), K)[np.repeat(valid, K)]
        cols = nearest[valid].reshape(-1)
        hard_s.append(states[rows]), hard_g.append(goals[cols]), hard_d.append(d[rows, cols])
    push = shares(np.concatenate(push_s), np.concatenate(push_g))
    hard = shares(np.concatenate(hard_s), np.concatenate(hard_g))
    print(f"\ndrawn at step {written} (network of step {evaluated[index]}); learned time of hard pairs median "
          f"{np.median(np.concatenate(hard_d)):.2f}")
    for key in push:
        print(f"  {key:30s} push {push[key]:9.4f}   hard {hard[key]:9.4f}" if key != "n" else
              f"  {'pairs':30s} push {push[key]:9d}   hard {hard[key]:9d}")
