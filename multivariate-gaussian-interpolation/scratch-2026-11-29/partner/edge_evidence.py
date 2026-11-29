"""Card L5's offline check: can a run's own experience find the graph's edges across walls (true time over the
learned + 3)? For each edge (learned time within the radius) of the stored graph, the fewest steps the stream took
from within REACH of one landmark to within REACH of the other ("observed"); an edge is contradicted when it was
traversed but never within its learned time (in full steps) times SLACK plus MARGIN, and unknown when never
traversed. Precision and recall of "contradicted" against the true list; how many true edges it would cut."""
import sys
from pathlib import Path

import jax
import jax.numpy as jnp
import numpy as np

from gcrl import graph, runs, time_to_goal
from gcrl.checks import config_of
from gcrl.training import environment_of

ROOT = Path("/home/cboost/Cboost/Experiments/multivariate-gaussian-interpolation")
RUN, AT = sys.argv[1], int(sys.argv[2])
MEMBER = next((int(a.split("=")[1]) for a in sys.argv if a.startswith("member=")), 0)
REACH = float(sys.argv[3]) if len(sys.argv) > 3 and "=" not in sys.argv[3] else 1.0  # full steps
record = next(r for r in runs.records(ROOT) if r["id"] == RUN)
config = config_of(record)
environment = environment_of(record["layout"], config)
pos = runs.experience(ROOT, RUN)["position"][MEMBER, :AT, 0]
folder = runs.tier_folder(ROOT, "large", runs.with_outputs(ROOT, record)) / "networks"
with np.load(folder / f"{AT:07d}.npz") as arrays:
    stored = runs.networks_from(dict(arrays))
nets = {k: [(jnp.asarray(w[MEMBER]), jnp.asarray(b[MEMBER])) for w, b in layers] for k, layers in stored.items()}
built, scale = graph.from_networks(nets)
scale = float(scale)
L = np.asarray(built.landmarks)
emb = jax.vmap(lambda o: time_to_goal.distance(config, environment).embedding(nets["time_to_goal"], o))
marks = emb(built.landmarks)
learned = np.asarray(jax.vmap(jax.vmap(time_to_goal.between, (None, 0)), (0, None))(marks, marks)) / scale
true = np.asarray(jax.vmap(jax.vmap(environment.true_steps, (None, 0)), (0, None))(built.landmarks, built.landmarks))
edge = (learned <= graph.RADIUS) & ~np.eye(len(L), dtype=bool)
wormhole = edge & (true > learned + 3)
if "learned-near" in sys.argv:  # near a landmark by the learned time, the shorter way, as the agent can tell it
    emb_pos = np.asarray(jax.lax.map(lambda o: time_to_goal.distance(config, environment).embedding(nets["time_to_goal"], o),
                                     jnp.asarray(pos), batch_size=512))
    both = jax.jit(jax.vmap(lambda e: jnp.minimum(jax.vmap(lambda m: time_to_goal.between(e, m))(marks),
                                                   jax.vmap(lambda m: time_to_goal.between(m, e))(marks))))
    apart = np.concatenate([np.asarray(both(jnp.asarray(emb_pos[i:i + 256]))) for i in range(0, len(pos), 256)]) / scale
    near = [np.flatnonzero(apart[:, k] <= REACH) for k in range(len(L))]
else:
    near = [np.flatnonzero(np.linalg.norm(pos[:, :2] - l[:2], axis=1) <= REACH * environment.step_scale) for l in L]
observed = np.full(learned.shape, np.inf)
for a, b in zip(*np.nonzero(edge)):
    i, j = near[a], near[b]
    if len(i) and len(j):
        k = np.searchsorted(j, i, side="right")
        ok = k < len(j)
        if ok.any():
            observed[a, b] = np.min(j[k[ok]] - i[ok])
if "both-ways" in sys.argv:  # an edge counts as traversed by the faster of its two ways
    observed = np.minimum(observed, observed.T)
print(f"{RUN} at {AT} reach {REACH} {'both ways' if 'both-ways' in sys.argv else ''}: {edge.sum()} edges, {wormhole.sum()} across walls; traversed {np.isfinite(observed[edge]).mean():.2f}")
for slack, margin in ((1.0, 1), (1.0, 2), (1.0, 3), (1.5, 1), (1.5, 2), (2.0, 3), (3.0, 4)):
    contradicted = edge & np.isfinite(observed) & (observed > learned * slack + margin)
    hit = (contradicted & wormhole).sum()
    print(f"  slack {slack} margin {margin}: contradicted {contradicted.sum()}, of them across walls {hit} "
          f"(precision {hit / max(contradicted.sum(), 1):.2f}, recall {hit / max(wormhole.sum(), 1):.2f}); "
          f"wormholes never traversed {(wormhole & ~np.isfinite(observed)).sum()}")
w = np.argwhere(wormhole)
false = edge & ~wormhole & np.isfinite(observed) & (observed > learned * 3.0 + 4)
print("  true edges cut at slack 3: true - learned p50", np.round(np.median((true - learned)[false]), 1) if false.any() else None,
      "observed p50", np.median(observed[false]) if false.any() else None)
missed = wormhole & ~(np.isfinite(observed) & (observed > learned * 2.0 + 3))
print(f"  missed at slack 2 margin 3: {missed.sum()}; of them never traversed {(missed & ~np.isfinite(observed)).sum()}; "
      f"traversed within learned x 2 + 3: {(missed & np.isfinite(observed)).sum()}")
print("  missed (learned, true, passage):", [(round(float(learned[a, b]), 1), round(float(true[a, b]), 1), float(observed[a, b]))
                                           for a, b in np.argwhere(missed)[:15]])
print("  wormholes: learned / true / observed:", [(round(learned[a, b], 1), round(true[a, b], 1), observed[a, b]) for a, b in w[:16]])
