"""Card I5j, offline: does layout-03's learned time put pairs across a thin wall close, and do far pairs' short times
run through such pairs?

On a run's last time-to-goal (`checks.acting`'s way of reading it), over a grid of free positions 0.5 apart
(cell quarters, x and y in 0.25 + 0.5 k):
  1. shortcuts: pairs with true time >= 5 steps and learned time < 2 steps; how many, between which regions,
     how far apart in space (steps of the step length).
  2. triangle: for far pairs (true 40 to 70) whose learned time is under half the truth, the intermediate grid
     points x (more than 1 step from s and from g in space) with d(s, x) + d(x, g) <= d(s, g) + SLACK; is a leg of
     such an x a shortcut? Compared with the share of shortcuts among all legs.

Regions of layout-03 (x = column, y = 12 - row's lower edge): the outer ring (x < 2 or x > 11 or y < 2 or y > 11
cells), the inner ring (column 3 or 9, row 3 or 9), the centre room (columns 5 to 7, rows 5 to 7), the gaps
(row 10 column 6: outer to inner; row 4 column 6: inner to centre).

    systemd-run --user --scope -p MemoryMax=6G -p MemorySwapMax=0 uv run python <this file> [RUN]
"""
import sys
from collections import Counter

import gcrl  # noqa: F401  before JAX

import jax
import jax.numpy as jnp
import numpy as np

from gcrl import checks, runs, time_to_goal
from gcrl.environment import maze_params, world
from gcrl_maze.geometry import is_free

RUN = sys.argv[1] if len(sys.argv) > 1 else "20261128-222123-probe-03"
SLACK = 0.5  # steps: an intermediate point is on the learned route when the two legs exceed d(s, g) by at most this

root = runs.repository(runs.working_tree())
record = next(found for found in runs.records(root) if found["id"] == runs.known(root, RUN))
config = checks.config_of(record)
environment = world(record["layout"], config.step_length, 0)
maze = maze_params(record["layout"], config.step_length, 0).maze
scale = float(environment.step_scale)
encoder = [(jnp.asarray(w[-1]), jnp.asarray(b[-1])) for w, b in runs.networks(root, RUN, 0, "time_to_goal")]
asked = time_to_goal.distance(config, environment)

side = int(maze.extent[0])
coords = 0.25 + 0.5 * np.arange(2 * side)
grid = np.array([(x, y) for y in coords for x in coords], dtype=np.float32)
free = np.asarray(jax.vmap(lambda p: is_free(maze, p))(jnp.asarray(grid)))
points = grid[free]
n = len(points)


def region(point):
    column, row = int(point[0]), 12 - int(point[1])
    if row == 10 and column == 6:
        return "gap outer-inner"
    if row == 4 and column == 6:
        return "gap inner-centre"
    if column in (1, 11) or row in (1, 11):
        return "outer"
    if 5 <= column <= 7 and 5 <= row <= 7:
        return "centre"
    return "inner"


regions = np.array([region(p) for p in points])
print(f"run {RUN}: {n} free grid points; regions {dict(Counter(regions))}", flush=True)

embedded = jax.jit(jax.vmap(lambda p: asked.embedding(encoder, p)))(jnp.asarray(points))
pairs_learned = jax.jit(jax.vmap(jax.vmap(time_to_goal.between, (None, 0)), (0, None)))
D = np.asarray(pairs_learned(embedded, embedded))
true_row = jax.jit(lambda s: jax.lax.map(lambda g: environment.true_steps(s, g), jnp.asarray(points), batch_size=512))
T = np.stack([np.asarray(true_row(jnp.asarray(p))) for p in points])
E = np.linalg.norm(points[:, None] - points[None], axis=-1) / scale
off = ~np.eye(n, dtype=bool)
print(f"true time: max {T.max():.1f}, finite {np.isfinite(T).all()}; learned: max {D.max():.1f}", flush=True)

for low, high in ((0, 5), (5, 10), (10, 20), (20, 40), (40, 70), (70, 200)):
    band = off & (T >= low) & (T < high)
    if band.any():
        print(f"  true {low:3d}-{high:3d}: pairs {band.sum():6d}  learned/true median {np.median(D[band] / T[band]):.2f}"
              f"  learned/space median {np.median(D[band] / E[band]):.2f}  corr(learned, true) "
              f"{np.corrcoef(D[band], T[band])[0, 1]:.2f}  corr(learned, space) {np.corrcoef(D[band], E[band])[0, 1]:.2f}")

print("\n1. shortcuts: true >= 5, learned < 2", flush=True)
short = off & (T >= 5) & (D < 2)
print(f"  {short.sum()} ordered pairs of {off.sum()} ({short.sum() / off.sum():.4%}); "
      f"of pairs with true >= 5: {short.sum() / (off & (T >= 5)).sum():.4%}")
if short.any():
    i, j = np.nonzero(short)
    print(f"  space apart (steps): min {E[i, j].min():.2f} median {np.median(E[i, j]):.2f} max {E[i, j].max():.2f}; "
          f"true: median {np.median(T[i, j]):.1f} max {T[i, j].max():.1f}; learned median {np.median(D[i, j]):.2f}")
    by_regions = Counter(tuple(sorted((regions[a], regions[b]))) for a, b in zip(i, j))
    print(f"  between regions: {dict(by_regions.most_common())}")
    order = np.argsort(D[i, j] / T[i, j])[:12]
    for k in order:
        a, b = i[k], j[k]
        print(f"    {tuple(points[a])} ({regions[a]}) -> {tuple(points[b])} ({regions[b]}): true {T[a, b]:.1f} "
              f"learned {D[a, b]:.2f} space {E[a, b]:.2f}")
for limit in (2.0, 3.0, 4.0):
    close = off & (E <= limit + 1e-6) & (T >= 5)
    if close.any():
        print(f"  pairs within {limit} steps in space with true >= 5: {close.sum()}, learned median "
              f"{np.median(D[close]):.2f}, under 2: {(D[close] < 2).mean():.2%}, under true/2: "
              f"{(D[close] < T[close] / 2).mean():.2%}")

print("\n2. triangle through the learned route", flush=True)
far = off & (T >= 40) & (T <= 70) & (D < T / 2)
print(f"  far pairs (true 40-70): {(off & (T >= 40) & (T <= 70)).sum()}, of which learned < true / 2: {far.sum()}")
fi, fj = np.nonzero(far)
rng = np.random.default_rng(0)
chosen = rng.choice(len(fi), min(3000, len(fi)), replace=False)
shortcut_leg, any_tight, compressed_leg, legs_ratio = [], [], [], []
best_split = []
for k in chosen:
    s, g = fi[k], fj[k]
    total = D[s] + D[:, g]
    away = (E[s] > 1.0) & (E[:, g] > 1.0)
    tight = away & (total <= D[s, g] + SLACK)
    any_tight.append(tight.any())
    if not tight.any():
        continue
    legs_short = short[s] | short[:, g]
    shortcut_leg.append(legs_short[tight].mean())
    # a leg compressed to under half its truth over at least 5 true steps: a looser shortcut
    loose = ((T[s] >= 5) & (D[s] < T[s] / 2)) | ((T[:, g] >= 5) & (D[:, g] < T[:, g] / 2))
    compressed_leg.append(loose[tight].mean())
    x = np.flatnonzero(tight)[np.argmin(total[tight])]
    best_split.append((D[s, x] / max(T[s, x], 1e-6), D[x, g] / max(T[x, g], 1e-6), T[s, x], T[x, g]))
print(f"  sampled {len(chosen)}; with a tight intermediate point: {np.mean(any_tight):.2%}")
print(f"  share of tight points with a shortcut leg (true >= 5, learned < 2): mean over pairs "
      f"{np.mean(shortcut_leg):.2%}; pairs where any tight point has one: {np.mean(np.array(shortcut_leg) > 0):.2%}")
print(f"  share of tight points with a leg under half its truth (true >= 5): {np.mean(compressed_leg):.2%}; "
      f"pairs where every tight point has one: {np.mean(np.array(compressed_leg) == 1):.2%}")
legs = np.array(best_split)
print(f"  best split's legs: learned/true of the more compressed leg median {np.median(legs[:, :2].min(1)):.2f}, "
      f"of the other {np.median(legs[:, :2].max(1)):.2f}; true lengths median {np.median(legs[:, 2]):.1f} and "
      f"{np.median(legs[:, 3]):.1f}")
print(f"  baseline: share of all (s, x) legs with true >= 5 that are shortcuts {short.sum() / (off & (T >= 5)).sum():.2%}")

# where are far pairs' compressions: by region pair
print("\n  far, compressed pairs by regions (count, median learned/true):")
by = {}
for s, g in zip(fi, fj):
    by.setdefault(tuple(sorted((regions[s], regions[g]))), []).append(D[s, g] / T[s, g])
for key, ratios in sorted(by.items(), key=lambda item: -len(item[1])):
    print(f"    {key}: {len(ratios)}, {np.median(ratios):.2f}")
allfar = off & (T >= 40) & (T <= 70)
print("  all far pairs by regions (count, median learned/true):")
by = {}
for s, g in zip(*np.nonzero(allfar)):
    by.setdefault(tuple(sorted((regions[s], regions[g]))), []).append(D[s, g] / T[s, g])
for key, ratios in sorted(by.items(), key=lambda item: -len(item[1])):
    print(f"    {key}: {len(ratios)}, {np.median(ratios):.2f}")
np.savez_compressed(f"/tmp/claude-1000/-home-cboost-Cboost-Experiments-multivariate-gaussian-interpolation/"
                    f"3c9e531c-dc66-46fb-b52c-1b8789274cda/scratchpad/shortcuts_{RUN}.npz",
                    points=points, D=D, T=T, regions=regions)
