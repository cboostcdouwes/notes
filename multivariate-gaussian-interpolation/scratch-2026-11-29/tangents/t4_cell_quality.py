"""Card T4, offline: why acting over the cell time cycles where the smooth graph time does not. On a run's last
networks, for random free pairs: each time against the true time (ratio median, share within 10 %), and how it changes
over a quarter step (0.125 units, 8 directions) against how the truth changes: the share of points where the best of
the 8 small moves by the time is not one that lowers the true time ("wrong turn"), and the time's rise along the true
best small move.

    systemd-run --user --scope -p MemoryMax=6G -p MemorySwapMax=0 uv run python <this file> RUN
"""
import sys

import gcrl  # noqa: F401

import jax
import jax.numpy as jnp
import numpy as np

from gcrl import checks, graph, learner, runs, time_to_goal
from gcrl.training import environment_of

RUN = sys.argv[1]
root = runs.repository(runs.working_tree())
record = next(found for found in runs.records(root) if found["id"] == runs.known(root, RUN))
config = checks.config_of(record)
environment = environment_of(record["layout"], config)
folder = runs.tier_folder(root, "large", runs.with_outputs(root, record)) / "networks"
step = sorted(int(file.stem) for file in folder.glob("*.npz"))[-1]
with np.load(folder / f"{step:07d}.npz") as arrays:
    stored = runs.networks_from(dict(arrays))
networks = {key: [(jnp.asarray(w[0]), jnp.asarray(b[0])) for w, b in layers] for key, layers in stored.items()}
built, scale = graph.from_networks(networks)
embedding = time_to_goal.distance(config, environment).embedding
embed = lambda o: embedding(networks["time_to_goal"], o)
radius = graph.RADIUS * scale
smooth = graph.embedded_time(embed, time_to_goal.between, built, radius, smooth=True, softness=config.graph_softness,
                             untrusted_weight=20.0)
from dataclasses import replace
cells = checks.recorded_cells(root, RUN, replace(config, graph_cells=0.5), environment, networks, 0, step)
size = 0.5 * float(environment.step_scale)
moved = graph.moved_coordinates(environment)
celled = graph.cell_time(embed, time_to_goal.between, cells, radius, size, moved, softness=config.graph_softness,
                         untrusted_weight=20.0)
keys = graph.cell_keys(built.landmarks, size, moved)
at = jnp.clip(jnp.searchsorted(cells.keys, keys), 0, cells.keys.shape[0] - 1)
walked = cells.keys[at] == keys
landmark_paths = jnp.where(walked[:, None] & walked[None, :], cells.paths[at][:, at], built.paths)
landmark_paths = jnp.where(jnp.eye(landmark_paths.shape[0], dtype=bool), 0.0, landmark_paths)
print(f"landmarks in a walked cell {float(walked.mean()):.2%}; their cell paths / graph paths median "
      f"{float(jnp.median((cells.paths[at][:, at] / built.paths)[jnp.isfinite(built.paths) & (built.paths > 0)])):.3f}")
hybrid = graph.embedded_time(embed, time_to_goal.between, graph.Graph(built.landmarks, landmark_paths), radius,
                             smooth=True, softness=config.graph_softness, untrusted_weight=20.0)
joined, floors = graph.joined_by_cells(cells, built, size, moved, scale)
floored = graph.embedded_time(embed, time_to_goal.between, joined, radius, smooth=True,
                              softness=config.graph_softness, untrusted_weight=20.0, floors=floors)
SLACK = float(sys.argv[2]) if len(sys.argv) > 2 else 2.0
larger = lambda s, g: jnp.maximum(floored(s, g), celled(s, g) - SLACK * scale)
times = {"smooth graph": smooth, "cells": celled, "landmarks, cell paths": hybrid, "floored": floored,
         f"max(floored, cells - {SLACK})": larger}

rng = np.random.default_rng(0)
starts, _ = jax.vmap(environment.reset)(jax.random.split(jax.random.PRNGKey(1), 600))
goals, _ = jax.vmap(environment.reset)(jax.random.split(jax.random.PRNGKey(2), 600))
true = jax.jit(jax.vmap(environment.true_steps))
T = np.asarray(true(starts, goals))
angles = np.linspace(0, 2 * np.pi, 8, endpoint=False)
moves = 0.125 * np.stack([np.cos(angles), np.sin(angles)], 1).astype(np.float32)
moved_starts = starts[:, None, :] + moves[None]  # (n, 8, 2); a move into a wall is left as it is (rare at 0.125)
T_moved = np.asarray(jax.jit(jax.vmap(jax.vmap(environment.true_steps, (0, None))))(moved_starts, goals))
best_true = np.argmin(T_moved, axis=1)
lowers = T_moved < T[:, None] - 0.05
far = T > 2
print(f"{RUN} at {step}: {len(T)} pairs, true median {np.median(T):.1f}; scale {float(scale):.3f}")
for name, time in times.items():
    D = np.asarray(jax.lax.map(lambda pair: time(*pair), (starts, goals), batch_size=50)) / float(scale)
    D_moved = np.asarray(jax.lax.map(lambda pair: jax.vmap(time, (0, None))(*pair), (moved_starts, goals),
                                     batch_size=10)) / float(scale)
    chosen = np.argmin(D_moved, axis=1)
    wrong = ~lowers[np.arange(len(T)), chosen]
    rise = D_moved[np.arange(len(T)), best_true] - D
    print(f"  {name:13s}: time / true median {np.median(D[far] / T[far]):.3f}, within 10 % {np.mean(np.abs(D[far] / T[far] - 1) < 0.1):.2%}; "
          f"best small move by the time is a wrong turn {wrong[far].mean():.2%}; along the true best small move the "
          f"time changes median {np.median(rise[far]):+.3f} (truth {np.median((T_moved[np.arange(len(T)), best_true] - T)[far]):+.3f}), "
          f"rises in {np.mean(rise[far] > 0):.2%}")
