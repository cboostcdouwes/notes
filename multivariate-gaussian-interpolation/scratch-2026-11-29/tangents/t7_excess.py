"""Card T7, offline: on layout-03, where do the learner's own goal-directed stretches take far more steps than its
learned time predicted, and do those places sit at walls?

The run's recorded experience: each stretch of steps with one commanded goal, up to its first arrival (within half a
step of the goal). For each step t before arrival: realized R = steps to arrival, predicted D = d(p_t, g) / scale with
the networks of the last evaluation before t (scale: the learned time of a full step, median d / true on open pairs),
and the true time T. Excess: R >= 2 D and R - D >= 5.
  1. Is the excess d's error (T >= 1.5 D) or the walk's waste (R >= 1.5 T)?
  2. Where d was wrong along the walk: the step of the stretch where d(p, g) rose most (the place the walk learned
     the predicted time was short). Its distance to the nearest wall and to the nearest wall corner that juts into
     the free space (a grid vertex with one wall cell of four) against all visited positions. A step's length is 0.5.

    systemd-run --user --scope -p MemoryMax=6G -p MemorySwapMax=0 uv run python <this file> [RUN]
"""
import sys

import gcrl  # noqa: F401  before JAX

import jax
import jax.numpy as jnp
import numpy as np

from gcrl import checks, runs, time_to_goal
from gcrl.environment import maze_params, world
from gcrl_maze.geometry import is_free

RUN = sys.argv[1] if len(sys.argv) > 1 else "20261128-222123-probe-03"
root = runs.repository(runs.working_tree())
record = next(found for found in runs.records(root) if found["id"] == runs.known(root, RUN))
config = checks.config_of(record)
environment = world(record["layout"], config.step_length, 0)
maze = maze_params(record["layout"], config.step_length, 0).maze
L = float(environment.step_scale)
found = runs.experience(root, RUN)
p = found["position"][0, :, 0].astype(np.float32)
g = found["goal"][0, :, 0].astype(np.float32)
steps_at = np.asarray(runs.curves(root, RUN)["steps"])
layers = runs.networks(root, RUN, 0, "time_to_goal")
asked = time_to_goal.distance(config, environment)
pair = jax.jit(jax.vmap(lambda encoder, s, goal: time_to_goal.between(asked.embedding(encoder, s), asked.embedding(encoder, goal)),
                        (None, 0, 0)))
true = jax.jit(jax.vmap(environment.true_steps))

# per step: the networks of the last evaluation at or before it (the first evaluation's before that)
which = np.clip(np.searchsorted(steps_at, np.arange(len(p)), side="right") - 1, 0, len(steps_at) - 1)
D = np.zeros(len(p))
for index in np.unique(which):
    chosen = which == index
    encoder = [(jnp.asarray(w[index]), jnp.asarray(b[index])) for w, b in layers]
    D[chosen] = np.asarray(pair(encoder, jnp.asarray(p[chosen]), jnp.asarray(g[chosen])))
T = np.concatenate([np.asarray(true(jnp.asarray(p[k:k + 2048]), jnp.asarray(g[k:k + 2048]))) for k in range(0, len(p), 2048)])
E = np.linalg.norm(p - g, axis=1) / L
open_ = (T - E < 0.25) & (T > 1)
scale = np.median(D[open_] / T[open_])
D = D / scale
print(f"{RUN}: {len(p)} steps; scale {scale:.3f}")

change = np.r_[True, np.any(g[1:] != g[:-1], axis=1)]
segment = np.cumsum(change) - 1
near = np.linalg.norm(p - g, axis=1) <= L / 2
R = np.full(len(p), np.nan)
peak = np.full(len(p), -1)
for s in range(segment.max() + 1):
    idx = np.flatnonzero(segment == s)
    hit = idx[near[idx]]
    if not len(hit):
        continue
    first = hit[0]
    before = idx[idx < first]
    R[before] = first - before
    for t in before:  # the step of the walk from t on where d(p, goal) rose most
        walk = np.arange(t, first + 1)
        rise = np.diff(D[walk])
        peak[t] = walk[np.argmax(rise)] if len(rise) else t
valid = np.isfinite(R) & (which >= 1)  # skip the stretch before the first evaluation's networks
excess = valid & (R >= 2 * D) & (R - D >= 5)
print(f"steps before an arrival (after the first evaluation): {valid.sum()}; excess (R >= 2 D, R - D >= 5): {excess.sum()}")
d_wrong = excess & (T >= 1.5 * D)
waste = excess & (R >= 1.5 * T)
print(f"  of the excess: d too short (T >= 1.5 D) {d_wrong.mean() / excess.mean():.2%}; walk wasted (R >= 1.5 T) "
      f"{waste.sum() / excess.sum():.2%}; both {np.sum(d_wrong & waste) / excess.sum():.2%}")
print(f"  medians on the excess: R {np.median(R[excess]):.1f}, D {np.median(D[excess]):.1f}, T {np.median(T[excess]):.1f}")

# geometry: distance to the nearest wall (by sampling) and to the nearest jutting corner
side = int(maze.extent[0])
cells = np.array([[bool(is_free(maze, jnp.array([x + 0.5, y + 0.5]))) for x in range(side)] for y in range(side)])
corners = []
for y in range(1, side):
    for x in range(1, side):
        around = cells[y - 1:y + 1, x - 1:x + 1]
        if (~around).sum() == 1:
            corners.append((x, y))
corners = np.array(corners, np.float32)
angles = np.linspace(0, 2 * np.pi, 24, endpoint=False)
ring = np.stack([np.cos(angles), np.sin(angles)], 1)
free_at = jax.jit(jax.vmap(lambda q: is_free(maze, q)))


def to_wall(points):
    out = np.full(len(points), np.inf)
    for r in (0.05, 0.1, 0.2, 0.3, 0.4, 0.5, 0.75, 1.0):
        ask = (points[:, None, :] + r * ring[None]).reshape(-1, 2)
        blocked = ~np.asarray(free_at(jnp.asarray(ask))).reshape(len(points), -1).all(axis=1)
        out = np.where(np.isinf(out) & blocked, r, out)
    return out


def to_corner(points):
    return np.min(np.linalg.norm(points[:, None] - corners[None], axis=-1), axis=1)


places = p[np.unique(peak[d_wrong])] if d_wrong.any() else np.zeros((0, 2))
base = p[valid]
for name, chosen in (("where d rose most on excess walks where d was short", places), ("all positions before arrivals", base)):
    wall, corner = to_wall(chosen), to_corner(chosen)
    print(f"  {name} ({len(chosen)}): within a step (0.5) of a wall {np.mean(wall <= 0.5):.2%}, within 0.2 of a wall "
          f"{np.mean(wall <= 0.2):.2%}; within a step of a jutting corner {np.mean(corner <= 0.5):.2%}, "
          f"within two steps {np.mean(corner <= 1.0):.2%}; corner distance median {np.median(corner):.2f}")
rise_size = np.array([D[t + 1] - D[t] for t in np.unique(peak[d_wrong]) if t + 1 < len(D)])
print(f"  the rise of d at those places: median {np.median(rise_size):.2f} steps, 90 % {np.quantile(rise_size, 0.9):.2f}")
