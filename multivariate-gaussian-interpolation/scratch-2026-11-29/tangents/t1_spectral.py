"""Card T1, offline: do coordinates built from the walked experience graph track the true time on wall pairs better
than the learned time does?

A run's recorded experience (every position it walked, in order). Places: cells of CELL units hashed from the
position with a random offset (so a cell may straddle a wall, as a general hash would; the straddling cells are
counted). Edges: only between the cells of consecutive steps (walked). On the largest connected component:
  - spectral: the K smallest non-trivial eigenvectors of the normalized Laplacian of the undirected walked graph,
    as coordinates D^-1/2 u, plain and weighted by 1/sqrt(eigenvalue) (truncated commute-time embedding);
  - hitting: mean first passage time of a uniform random walk over the directed walked edges (asymmetric), on the
    largest strongly connected component;
  - walked shortest path: Dijkstra over the walked edges, directed, each edge its length in steps (T4's reference).
Pairs of cells sampled; truth: the true time between their mean positions (the door's own time on a door run);
straight line in steps. Walled: true - straight >= 3. Spearman rank correlation with the truth per band of true time,
on walled and open pairs, for each against the run's last learned d on the same points.

    systemd-run --user --scope -p MemoryMax=6G -p MemorySwapMax=0 uv run python <this file> RUN [CELL] [K] [OFFSET] [FIRST]  (FIRST: only the first steps of experience; OFFSET: the hash grid's shift; random when left out)
"""
import sys

import gcrl  # noqa: F401  before JAX

import jax
import jax.numpy as jnp
import numpy as np
import scipy.sparse as sp
from scipy.sparse.csgraph import connected_components, dijkstra
from scipy.sparse.linalg import eigsh
from scipy.stats import spearmanr

from gcrl import checks, runs, time_to_goal
from gcrl.environment import maze_params
from gcrl.training import environment_of
from gcrl_maze import door

RUN = sys.argv[1]
CELL = float(sys.argv[2]) if len(sys.argv) > 2 else 0.25
K = int(sys.argv[3]) if len(sys.argv) > 3 else 16
PAIRS = 20000
rng = np.random.default_rng(0)

root = runs.repository(runs.working_tree())
record = next(found for found in runs.records(root) if found["id"] == runs.known(root, RUN))
config = checks.config_of(record)
environment = environment_of(record["layout"], config)
params = maze_params(record["layout"], config.step_length, config.max_steps)
maze, length = params.maze, float(params.step_length)
scale = float(environment.step_scale)
if config.variant == "one-way-door":
    one_way = door.make(maze)
    truth_chunk = jax.jit(jax.vmap(lambda s, g: door.distance(maze, one_way, s, g) / length))
else:
    one_way = None
    truth_chunk = jax.jit(jax.vmap(lambda s, g: environment.true_steps(s, g)))


def truth(s, g, chunk=4096):
    """True times of pairs, in chunks so that memory stays bounded."""
    s, g = np.asarray(s, np.float32), np.asarray(g, np.float32)
    pad = (-len(s)) % chunk
    s, g = np.concatenate([s, np.repeat(s[:1], pad, 0)]), np.concatenate([g, np.repeat(g[:1], pad, 0)])
    out = [np.asarray(truth_chunk(jnp.asarray(s[k:k + chunk]), jnp.asarray(g[k:k + chunk]))) for k in range(0, len(s), chunk)]
    return np.concatenate(out)[:len(s) - pad]

found = runs.experience(root, RUN)
FIRST = int(sys.argv[5]) if len(sys.argv) > 5 else None  # only the first FIRST steps of experience
position = found["position"][0, :FIRST, 0].astype(np.float64)
reset = found["reset"][0, :FIRST, 0]
offset = rng.uniform(0, CELL, 2) if len(sys.argv) <= 4 else np.full(2, float(sys.argv[4]))
keys = np.floor((position + offset) / CELL).astype(np.int64)
_, cell = np.unique(keys, axis=0, return_inverse=True)
cell = cell.ravel()
n = cell.max() + 1
centre = np.zeros((n, 2))
np.add.at(centre, cell, position)
centre /= np.bincount(cell, minlength=n)[:, None]
walked = ~reset[1:] & (cell[1:] != cell[:-1])
src, dst = cell[:-1][walked], cell[1:][walked]
directed = sp.coo_matrix((np.ones(len(src)), (src, dst)), shape=(n, n)).tocsr()
directed.data[:] = 1.0
undirected = ((directed + directed.T) > 0).astype(float)
print(f"{RUN} ({record['layout']}, {config.variant}): {len(position)} positions, {n} cells of {CELL}, "
      f"{directed.nnz} directed walked edges, resets {reset.sum()}")

# straddling cells: members more than 1.5 true steps apart (both ways for the door)
members = [np.flatnonzero(cell == c) for c in range(n)]
probe_s, probe_g, owner = [], [], []
for c, idx in enumerate(members):
    if len(idx) > 1:
        pick = rng.choice(idx, min(12, len(idx)), replace=False)
        for a in pick:
            for b in pick:
                if a != b:
                    probe_s.append(position[a]); probe_g.append(position[b]); owner.append(c)
spread = np.asarray(truth(jnp.asarray(np.array(probe_s), jnp.float32), jnp.asarray(np.array(probe_g), jnp.float32)))
straddle = np.zeros(n, bool)
np.logical_or.at(straddle, np.array(owner), spread > 1.5)
print(f"cells straddling a wall (two members > 1.5 true steps apart): {straddle.sum()} of {n}")

_, label = connected_components(undirected, directed=False)
big = np.flatnonzero(label == np.bincount(label).argmax())
_, strong = connected_components(directed, directed=True, connection="strong")
big_strong = np.flatnonzero(strong == np.bincount(strong).argmax())
print(f"largest component {len(big)} cells, largest strongly connected {len(big_strong)}")

W = undirected[big][:, big]
degree = np.asarray(W.sum(1)).ravel()
inv_sqrt = 1 / np.sqrt(degree)
L = sp.identity(len(big)) - sp.diags(inv_sqrt) @ W @ sp.diags(inv_sqrt)
values, vectors = eigsh(L, k=K + 1, sigma=-1e-3, which="LM")
order = np.argsort(values)
values, vectors = values[order][1:], vectors[:, order][:, 1:]
coords = inv_sqrt[:, None] * vectors
print(f"eigenvalues {np.round(values[:6], 5)} ... {values[-1]:.4f}")
spectral_plain = np.zeros((n, K)); spectral_plain[big] = coords
spectral_weighted = np.zeros((n, K)); spectral_weighted[big] = coords / np.sqrt(values)

S = directed[big_strong][:, big_strong]
out = np.asarray(S.sum(1)).ravel()
P = (sp.diags(1 / out) @ S).toarray()
m = len(big_strong)
w, v = np.linalg.eig(P.T)
pi = np.real(v[:, np.argmin(np.abs(w - 1))]); pi = pi / pi.sum()
Z = np.linalg.inv(np.eye(m) - P + np.outer(np.ones(m), pi))
hit = np.full((n, n), np.nan)
hit[np.ix_(big_strong, big_strong)] = (np.diag(Z)[None, :] - Z) / pi[None, :]

i, j = directed.nonzero()
edge = sp.coo_matrix((np.linalg.norm(centre[i] - centre[j], axis=1) / scale + 1e-6, (i, j)), shape=(n, n)).tocsr()
path = dijkstra(edge, directed=True, indices=big_strong)
walked_path = np.full((n, n), np.inf); walked_path[big_strong] = path

pool = big_strong
s_idx = rng.choice(pool, PAIRS); g_idx = rng.choice(pool, PAIRS)
keep = s_idx != g_idx
s_idx, g_idx = s_idx[keep], g_idx[keep]
T = np.asarray(truth(jnp.asarray(centre[s_idx], jnp.float32), jnp.asarray(centre[g_idx], jnp.float32)))
E = np.linalg.norm(centre[s_idx] - centre[g_idx], axis=1) / scale
ok = np.isfinite(T) & ~straddle[s_idx] & ~straddle[g_idx]

encoder = [(jnp.asarray(w_[-1]), jnp.asarray(b_[-1])) for w_, b_ in runs.networks(root, RUN, 0, "time_to_goal")]
asked = time_to_goal.distance(config, environment)
embed = jax.jit(jax.vmap(lambda p: asked.embedding(encoder, p)))
D = np.asarray(jax.vmap(time_to_goal.between)(embed(jnp.asarray(centre[s_idx], jnp.float32)),
                                               embed(jnp.asarray(centre[g_idx], jnp.float32))))
D_back = np.asarray(jax.vmap(time_to_goal.between)(embed(jnp.asarray(centre[g_idx], jnp.float32)),
                                                    embed(jnp.asarray(centre[s_idx], jnp.float32))))
measures = {
    "learned d": D,
    "spectral plain": np.linalg.norm(spectral_plain[s_idx] - spectral_plain[g_idx], axis=1),
    "spectral weighted": np.linalg.norm(spectral_weighted[s_idx] - spectral_weighted[g_idx], axis=1),
    "hitting time": hit[s_idx, g_idx],
    "walked path": walked_path[s_idx, g_idx],
    "straight line": E,
}
walled, opened = ok & (T - E >= 3), ok & (T - E < 0.25)
print(f"pairs {ok.sum()} (straddling cells dropped), walled {walled.sum()}, open {opened.sum()}")
print("Spearman with the true time (walled | open), per band of true time:")
for low, high in ((0, 1000), (5, 20), (20, 40), (40, 1000)):
    band = (T >= low) & (T < high)
    line = []
    for name, value in measures.items():
        parts = []
        for mask in (walled & band, opened & band):
            parts.append(f"{spearmanr(value[mask], T[mask]).statistic:5.2f}" if mask.sum() > 30 else "  -  ")
        line.append(f"{name} {parts[0]} | {parts[1]}")
    print(f"  true {low}-{high} (walled {(walled & band).sum()}, open {(opened & band).sum()}): " + ";  ".join(line))
print("after one scale per measure (median true / measure over pairs with true >= 5): median |scaled - true| / true, walled | open")
far = ok & (T >= 5)
print("  " + ";  ".join(
    f"{name} {np.median(np.abs(v * np.nanmedian(T[far] / v[far]) - T)[walled] / T[walled]):.2f} | "
    f"{np.median(np.abs(v * np.nanmedian(T[far] / v[far]) - T)[opened & far] / T[opened & far]):.2f}"
    for name, v in measures.items()))
print("walled pairs: corr of each with the true time after the best monotone map is the Spearman above; "
      "median walked path / true on walled", f"{np.median(measures['walked path'][walled] / T[walled]):.2f}")

if one_way is not None:
    AT, LOW, HIGH = one_way.at, one_way.low, one_way.high
    y = (LOW + HIGH) / 2
    print(f"\ndoor at x = {AT}, y in [{LOW}, {HIGH}]: from right of it to left of it, and back")
    def nearest(p):
        return int(big_strong[np.argmin(np.linalg.norm(centre[big_strong] - p, axis=1))])
    for dx in (0.25, 0.5, 1.0, 2.0):
        a, b = nearest(np.array([AT + 0.25, y])), nearest(np.array([AT - dx, y]))
        t_ab = float(truth(jnp.asarray(centre[[a]], jnp.float32), jnp.asarray(centre[[b]], jnp.float32))[0])
        t_ba = float(truth(jnp.asarray(centre[[b]], jnp.float32), jnp.asarray(centre[[a]], jnp.float32))[0])
        d_ab = float(time_to_goal.between(embed(jnp.asarray(centre[[a]], jnp.float32))[0], embed(jnp.asarray(centre[[b]], jnp.float32))[0]))
        print(f"  {np.round(centre[a], 2)} -> {np.round(centre[b], 2)}: true {t_ab:.1f} (back {t_ba:.1f}); learned {d_ab:.2f}; "
              f"hitting {hit[a, b]:.0f} (back {hit[b, a]:.0f}); walked path {walked_path[a, b]:.1f} (back {walked_path[b, a]:.1f}); "
              f"spectral w {np.linalg.norm(spectral_weighted[a] - spectral_weighted[b]):.3f}")
    # hitting-time asymmetry as a sign of the door: ratio of hit(a,b) to hit(b,a) for door pairs vs typical pairs
    ratio = hit[s_idx, g_idx] / hit[g_idx, s_idx]
    true_ratio = T / np.asarray(truth(jnp.asarray(centre[g_idx], jnp.float32), jnp.asarray(centre[s_idx], jnp.float32)))
    asym = ok & (true_ratio > 1.5)
    print(f"  pairs where the true time is > 1.5x its reverse: {asym.sum()}; hitting ratio median {np.nanmedian(ratio[asym]):.2f} "
          f"(all pairs {np.nanmedian(ratio[ok]):.2f}); learned ratio median "
          f"{np.median(D[asym] / D_back[asym]):.2f}; true ratio median {np.median(true_ratio[asym]):.2f}")
