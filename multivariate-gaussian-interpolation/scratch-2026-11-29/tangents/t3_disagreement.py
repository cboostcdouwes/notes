"""Card T3, offline: do two independently trained learned times disagree more on wall-crossing pairs than on open
pairs at equal true time?

Two runs' last time-to-goal networks on a grid of free positions 0.5 apart (x, y in 0.25 + 0.5 k), the true time
(`environment.true_steps`) and the straight line (in steps). A pair is *walled* when its true time exceeds the
straight line by at least WALL steps, *open* when by under OPEN steps. In bands of true time: the median of
|d_a - d_b| (each d rescaled by its median d / true on open pairs, so a scale difference is not counted as
disagreement), the ratio walled / open (the card passes at > 2), and how well |d_a - d_b| ranks the error
max(T - mean d, 0) over all pairs (Spearman). Also the pessimistic time max(d_a, d_b) against either one.

    systemd-run --user --scope -p MemoryMax=6G -p MemorySwapMax=0 uv run python <this file> RUN_A[:MEMBER] RUN_B[:MEMBER]
"""
import sys

import gcrl  # noqa: F401  before JAX

import jax
import jax.numpy as jnp
import numpy as np
from scipy.stats import mannwhitneyu, spearmanr

from gcrl import checks, runs, time_to_goal
from gcrl.environment import maze_params, world
from gcrl_maze.geometry import is_free

RUN_A, RUN_B = sys.argv[1], sys.argv[2]
WALL, OPEN = 3.0, 0.25

root = runs.repository(runs.working_tree())


def learned(named, points):
    run, _, member = named.partition(":")
    record = next(found for found in runs.records(root) if found["id"] == runs.known(root, run))
    config = checks.config_of(record)
    environment = world(record["layout"], config.step_length, 0)
    encoder = [(jnp.asarray(w[-1]), jnp.asarray(b[-1])) for w, b in runs.networks(root, run, int(member or 0), "time_to_goal")]
    asked = time_to_goal.distance(config, environment)
    embedded = jax.jit(jax.vmap(lambda p: asked.embedding(encoder, p)))(jnp.asarray(points))
    pairs = jax.jit(jax.vmap(jax.vmap(time_to_goal.between, (None, 0)), (0, None)))
    return np.asarray(pairs(embedded, embedded)), record, config, environment


record = next(found for found in runs.records(root) if found["id"] == runs.known(root, RUN_A.partition(":")[0]))
config = checks.config_of(record)
environment = world(record["layout"], config.step_length, 0)
maze = maze_params(record["layout"], config.step_length, 0).maze
scale = float(environment.step_scale)
side = int(maze.extent[0])
coords = 0.25 + 0.5 * np.arange(2 * side)
grid = np.array([(x, y) for y in coords for x in coords], dtype=np.float32)
free = np.asarray(jax.vmap(lambda p: is_free(maze, p))(jnp.asarray(grid)))
points = grid[free]
n = len(points)

Da, record_a, _, _ = learned(RUN_A, points)
Db, record_b, _, _ = learned(RUN_B, points)
assert record_a["layout"] == record_b["layout"]
true_row = jax.jit(lambda s: jax.lax.map(lambda g: environment.true_steps(s, g), jnp.asarray(points), batch_size=512))
T = np.stack([np.asarray(true_row(jnp.asarray(p))) for p in points])
E = np.linalg.norm(points[:, None] - points[None], axis=-1) / scale
off = ~np.eye(n, dtype=bool)
walled = off & (T - E >= WALL)
opened = off & (T - E < OPEN)
print(f"{record['layout']}: {RUN_A} vs {RUN_B}; {n} free points, walled pairs {walled.sum()}, open {opened.sum()}")
ka = np.median(Da[opened & (T > 1)] / T[opened & (T > 1)])
kb = np.median(Db[opened & (T > 1)] / T[opened & (T > 1)])
print(f"scale (median d/true on open pairs): a {ka:.3f}, b {kb:.3f}; raw corr(Da, Db) all pairs "
      f"{np.corrcoef(Da[off], Db[off])[0, 1]:.3f}")
da, db = Da / ka, Db / kb
gap = np.abs(da - db)
mean = (da + db) / 2
for low, high in ((2, 5), (5, 10), (10, 20), (20, 40), (40, 80)):
    band = (T >= low) & (T < high)
    w, o = walled & band, opened & band
    if w.sum() < 20 or o.sum() < 20:
        print(f"  true {low:2d}-{high:2d}: walled {w.sum()}, open {o.sum()} (too few)")
        continue
    gw, go = np.median(gap[w]), np.median(gap[o])
    print(f"  true {low:2d}-{high:2d}: walled {w.sum():6d} |da-db| median {gw:.2f} (mean {gap[w].mean():.2f}); "
          f"open {o.sum():6d} median {go:.2f} (mean {gap[o].mean():.2f}); ratio {gw / go:.2f}; "
          f"mean d / true walled {np.median(mean[w] / T[w]):.2f} open {np.median(mean[o] / T[o]):.2f}; "
          f"AUC(gap tells walled from open) {mannwhitneyu(gap[w], gap[o]).statistic / (w.sum() * o.sum()):.2f}; "
          f"walled under-estimate median {np.median(T[w] - mean[w]):.1f} steps")
error = np.maximum(T - mean, 0)
rho = spearmanr(gap[off], error[off]).statistic
rho_rel = spearmanr(gap[off] / np.maximum(mean[off], 1), error[off] / T[off]).statistic
print(f"Spearman(|da-db|, under-estimate) all pairs {rho:.3f}; relative forms {rho_rel:.3f}")
pess = np.maximum(da, db)
for name, d in (("a", da), ("b", db), ("max", pess), ("mean", mean)):
    print(f"  {name:4s}: walled median d/true {np.median(d[walled] / T[walled]):.3f}, open {np.median(d[opened & (T > 1)] / T[opened & (T > 1)]):.3f}; "
          f"walled corr with true {np.corrcoef(d[walled], T[walled])[0, 1]:.3f}")
far = off & (T >= 5)
under = far & (T - mean >= np.maximum(3, 0.25 * T))
fine = far & (np.abs(T - mean) < 0.1 * T)
print(f"pairs with true >= 5: {far.sum()}; under-estimated by >= max(3, 25 %): {under.sum()}; within 10 %: {fine.sum()}")
for tau in (1.0, 2.0, 3.0):
    flagged = gap >= tau
    print(f"  flag |da-db| >= {tau}: catches {flagged[under].mean():.2%} of under-estimated, flags {flagged[fine].mean():.2%} "
          f"of right ones; under-estimated share among flagged {under[flagged & far].mean():.2%} (base {under[far].mean():.2%})")
