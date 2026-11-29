"""Card T4, draft: the walked cells built inside JAX (fixed capacity, vmappable), checked against `graph.cells`
(numpy and scipy) on a run's recorded experience: same keys, centres and shortest paths.

    systemd-run --user --scope -p MemoryMax=6G -p MemorySwapMax=0 uv run python <this file> RUN
"""
import sys
import time

import gcrl  # noqa: F401

import jax
import jax.numpy as jnp
import numpy as np

from gcrl import checks, graph, runs, time_to_goal
from gcrl.training import environment_of

SENTINEL = np.iinfo(np.int32).max
CAPACITY = 2048


def cells_in_jax(embed, between, observations, valid, follows, following, size, moved, capacity=CAPACITY,
                 onward=graph.CELL_ONWARD):
    keys = jnp.where(valid, graph.cell_keys(observations, size, moved), SENTINEL)
    ordered = jnp.sort(keys)
    first = jnp.concatenate([jnp.array([True]), ordered[1:] != ordered[:-1]]) & (ordered != SENTINEL)
    slot = jnp.cumsum(first) - 1
    unique = jnp.full(capacity, SENTINEL, jnp.int32).at[jnp.where(first, slot, capacity)].set(ordered, mode="drop")
    index = jnp.clip(jnp.searchsorted(unique, keys), 0, capacity - 1)
    inside = valid & (unique[index] == keys)
    counts = jax.ops.segment_sum(inside.astype(jnp.float32), index, capacity)
    centres = jax.ops.segment_sum(jnp.where(inside[:, None], observations, 0.0), index, capacity) / jnp.maximum(counts, 1)[:, None]
    marks = jax.vmap(embed)(centres)
    a, b = index, index[following]
    edge = follows & inside & inside[following] & (a != b)
    weights = jnp.where(edge, jnp.maximum(jax.vmap(between)(marks[a], marks[b]), 1e-6), jnp.inf)
    matrix = jnp.full((capacity, capacity), jnp.inf).at[a, b].min(weights)
    paths = graph.shortest_paths(matrix)
    values, successors = jax.lax.top_k(-matrix, onward - 1)
    own = jnp.arange(capacity)[:, None]
    successors = jnp.concatenate([own, jnp.where(jnp.isfinite(values), successors, own)], axis=1)
    return graph.Cells(unique, centres, paths, successors.astype(jnp.int32))


if __name__ == "__main__":
    RUN = sys.argv[1]
    root = runs.repository(runs.working_tree())
    record = next(found for found in runs.records(root) if found["id"] == runs.known(root, RUN))
    config = checks.config_of(record)
    environment = environment_of(record["layout"], config)
    stored = {key: [(jnp.asarray(w[-1]), jnp.asarray(b[-1])) for w, b in layers]
              for key, layers in [("time_to_goal", runs.networks(root, RUN, 0, "time_to_goal"))]}
    asked = time_to_goal.distance(config, environment)
    embed = lambda o: asked.embedding(stored["time_to_goal"], o)
    pair = lambda a, b: time_to_goal.between(embed(a), embed(b))
    found = runs.experience(root, RUN)
    obs = found["position"][0, :, 0].astype(np.float32)
    resets = found["reset"][0, :, 0]
    size = 0.5 * float(environment.step_scale)
    moved = graph.moved_coordinates(environment)
    started = time.time()
    reference = graph.cells(pair, obs, resets, size, moved)
    print(f"numpy cells: {len(reference.keys)} in {time.time() - started:.1f} s")
    m = len(obs)
    following = np.minimum(np.arange(m) + 1, m - 1)
    follows = np.r_[~resets[1:], False]
    built = jax.jit(lambda o, v, f, n: cells_in_jax(embed, time_to_goal.between, o, v, f, n, size, moved))
    started = time.time()
    mine = built(jnp.asarray(obs), jnp.ones(m, bool), jnp.asarray(follows), jnp.asarray(following))
    jax.block_until_ready(mine)
    print(f"jax cells in {time.time() - started:.1f} s (with compiling)")
    n = len(reference.keys)
    print("keys equal", bool(np.all(np.asarray(mine.keys[:n]) == np.asarray(reference.keys))),
          "rest sentinel", bool(np.all(np.asarray(mine.keys[n:]) == SENTINEL)))
    print("centres max diff", float(np.max(np.abs(np.asarray(mine.centres[:n]) - np.asarray(reference.centres)))))
    p_ref, p_mine = np.asarray(reference.paths), np.asarray(mine.paths[:n, :n])
    finite = np.isfinite(p_ref)
    print("paths: same finiteness", bool(np.all(finite == np.isfinite(p_mine))),
          "max relative diff", float(np.max(np.abs(p_ref[finite] - p_mine[finite]) / np.maximum(p_ref[finite], 1e-3))))
    print("successor sets equal (first 200 cells)", all(
        set(np.asarray(mine.onward[c])) == set(np.asarray(reference.onward[c])) for c in range(min(200, n))))
