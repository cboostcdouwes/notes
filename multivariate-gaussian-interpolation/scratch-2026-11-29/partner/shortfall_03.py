"""Card L4: where layout-03's remaining shortfall goes. For a run's stored networks at a step, the 50 evaluation runs
as acted (optionally with settings changed), each step before a run first comes within one true step of its goal
classed as: progress (the true time falls by at least 0.8 of a step), slow (falls by 0.3 to 0.8), standing (moves
under 0.05 units), cycling (back within 0.02 units of where it was two steps before), toward a wall (the true time
does not fall by 0.3 while the straight-line distance falls: drawn at the goal through a wall), and other no-progress
moves; each split by whether the goal was within 3 true steps. Runs that never come within a step: their remaining
true time at the end and at their record."""
import sys
from dataclasses import replace
from pathlib import Path

import jax
import jax.numpy as jnp
import numpy as np

from gcrl import evaluation, learner, runs
from gcrl.checks import config_of
from gcrl.training import environment_of

ROOT = Path("/home/cboost/Cboost/Experiments/multivariate-gaussian-interpolation")
RUN, AT = sys.argv[1], int(sys.argv[2])
changes = dict(item.split("=") for item in sys.argv[3:]
               if "=" in item and item.split("=")[0] not in ("member", "scale", "evrule"))
MEMBER = next((int(item.split("=")[1]) for item in sys.argv[3:] if item.startswith("member=")), 0)
record = next(r for r in runs.records(ROOT) if r["id"] == RUN)
config = config_of(record)
typed = {k: (type(getattr(config, k))(v) if not isinstance(getattr(config, k), bool) else v == "true")
         for k, v in changes.items()}
config = replace(config, **typed)
environment = environment_of(record["layout"], config)
folder = runs.tier_folder(ROOT, "large", runs.with_outputs(ROOT, record)) / "networks"
with np.load(folder / f"{AT:07d}.npz") as arrays:
    stored = runs.networks_from(dict(arrays))
nets = {k: [(jnp.asarray(w[MEMBER]), jnp.asarray(b[MEMBER])) for w, b in layers] for k, layers in stored.items()}
SCALE = next((float(item.split("=")[1]) for item in sys.argv[3:] if item.startswith("scale=")), None)
if SCALE:  # the graph's scale measured by observed travel (`scale_check.py`), and its edges rebuilt with it
    from scipy.sparse.csgraph import csgraph_from_dense, shortest_path
    from gcrl import graph, time_to_goal
    built, _ = graph.from_networks(nets)
    emb = jax.vmap(lambda o: time_to_goal.distance(config, environment).embedding(nets["time_to_goal"], o))
    marks = emb(built.landmarks)
    apart = np.asarray(jax.lax.map(lambda row: jax.vmap(lambda m: time_to_goal.between(row, m))(marks), marks,
                                   batch_size=8), np.float64)
    weights = np.where(apart <= graph.RADIUS * SCALE, np.maximum(apart, 1e-6), np.inf)
    np.fill_diagonal(weights, np.inf)
    paths = shortest_path(csgraph_from_dense(weights, null_value=np.inf), method="D")
    (landmarks, _), (old_scale, _) = nets["graph"]
    scaled = jnp.full_like(old_scale, SCALE)
    nets["graph"] = [(landmarks, jnp.asarray(paths, jnp.float32)), (scaled, scaled.reshape(scaled.shape[:-1]))]
    print(f"scale {SCALE} (stored {float(old_scale.reshape(-1)[0]):.2f}), graph rebuilt")
PRUNE = any(flag in sys.argv[3:] for flag in ("prune", "truepaths", "evidence", "nocut"))  # an oracle: the graph without its edges across walls (true time over learned + 3)
if PRUNE:
    from scipy.sparse.csgraph import csgraph_from_dense, shortest_path
    from gcrl import graph, time_to_goal
    built, scale = graph.from_networks(nets)
    emb = jax.vmap(lambda o: time_to_goal.distance(config, environment).embedding(nets["time_to_goal"], o))
    marks = emb(built.landmarks)
    learned_apart = np.asarray(jax.vmap(jax.vmap(time_to_goal.between, (None, 0)), (0, None))(marks, marks), np.float64)
    true_apart = np.asarray(jax.vmap(jax.vmap(environment.true_steps, (None, 0)), (0, None))(built.landmarks,
                                                                                         built.landmarks))
    crossing = true_apart > learned_apart / float(scale) + 3
    if "nocut" in sys.argv[3:]:  # the graph rebuilt from the present learned time with no edge cut
        crossing = np.zeros_like(crossing)
    if "evidence" in sys.argv[3:]:  # cut what the run's own stream contradicts (positions within a full step of a
        # landmark; passages over learned x 2 + 3 full steps), as `--edge-cleanup` does
        pos = runs.experience(ROOT, RUN)["position"][MEMBER, :AT, 0]
        L = np.asarray(built.landmarks)
        near = [np.flatnonzero(np.linalg.norm(pos[:, :environment.action_dimensions] - l[:environment.action_dimensions], axis=1) <= environment.step_scale) for l in L]
        steps_apart = learned_apart / float(scale)
        observed = np.full(steps_apart.shape, np.inf)
        for a, b in zip(*np.nonzero(steps_apart <= graph.RADIUS)):
            i, j = near[a], near[b]
            if len(i) and len(j):
                k = np.searchsorted(j, i, side="right"); ok = k < len(j)
                if ok.any():
                    observed[a, b] = np.min(j[k[ok]] - i[ok])
        if "evsym" in sys.argv[3:]:  # a pair counts as passed by the faster of its two ways
            observed = np.minimum(observed, observed.T)
        slack, margin = next((tuple(map(float, a.split("=")[1].split(","))) for a in sys.argv[3:]
                              if a.startswith("evrule=")), (2.0, 3.0))
        crossing = np.isfinite(observed) & (observed > steps_apart * slack + margin)
    weights = np.where((learned_apart <= graph.RADIUS * float(scale)) & ~crossing, np.maximum(learned_apart, 1e-6), np.inf)
    np.fill_diagonal(weights, np.inf)
    pruned = shortest_path(csgraph_from_dense(weights, null_value=np.inf), method="D")
    print(f"pruned {int(np.sum(crossing & (learned_apart <= graph.RADIUS * float(scale))))} edges across walls")
    if "truepaths" in sys.argv[3:]:  # an oracle: the routes between landmarks at their true times, in learned units
        pruned = true_apart * float(scale)
        print("paths: the true times between landmarks")
    (landmarks, _), rest = nets["graph"]
    nets["graph"] = [(landmarks, jnp.asarray(pruned, jnp.float32)), rest]
if "truelegs" in sys.argv[3:]:  # an oracle: the smooth T's legs (state to landmark, landmark to goal, and the direct
    # route) at their true times, in learned units; the routes between landmarks as learned
    from gcrl import graph as graph_module
    plain_time = graph_module.embedded_time

    def true_legs(embed, between, built, radius, nearest=4, smooth=False, softness=0.0, untrusted_weight=1.0,
                  nearest_place=None):
        unit = radius / graph_module.RADIUS
        true = lambda a, b: jnp.reshape(jax.vmap(environment.true_steps, (0, None))(a[None], b), (-1,))[0] * unit

        def through(state, goal):
            u = lambda d: graph_module.untrusted(d, radius, untrusted_weight)
            out = jax.vmap(lambda mark: true(state, mark))(built.landmarks)
            into = jax.vmap(lambda mark: true(mark, goal))(built.landmarks)
            onward = jnp.min(built.paths + u(into)[None, :], axis=1)
            routes = jnp.concatenate([u(true(state, goal))[None], u(out) + onward])
            temperature = softness * radius / graph_module.RADIUS
            return -temperature * jax.nn.logsumexp(-routes / temperature) if softness else jnp.min(routes)
        return through
    graph_module.embedded_time = true_legs
    print("legs: true times")
if "evidencelegs" in sys.argv[3:]:  # legs only to landmarks the graph joins (after the cut) to the landmark
    # nearest each end by position: a leg across a wall to a landmark the stream never joined is not taken
    from gcrl import graph as graph_module
    joined = jnp.asarray(((pruned <= graph.RADIUS * float(scale)) if "pathjoin" in sys.argv[3:] else np.isfinite(weights))
                         | np.eye(len(weights), dtype=bool))  # within the radius by the cut graph's paths, or one edge

    def joined_legs(embed, between, built, radius, nearest=4, smooth=False, softness=0.0, untrusted_weight=1.0,
                    nearest_place=None):
        marks = jax.vmap(embed)(built.landmarks)
        nearest_to = lambda x: jnp.argmin(jnp.linalg.norm(built.landmarks[:, :2] - x[:2], axis=-1))

        def through(state, goal):
            here, there = embed(state), embed(goal)
            u = lambda d: graph_module.untrusted(d, radius, untrusted_weight)
            a, b = nearest_to(state), nearest_to(goal)
            out = jnp.where(joined[a], jax.vmap(lambda m: between(here, m))(marks), jnp.inf)
            into = jnp.where(joined[:, b], jax.vmap(lambda m: between(m, there))(marks), jnp.inf)
            direct = jnp.where(joined[a, b], between(here, there), jnp.inf)
            onward = jnp.min(built.paths + u(into)[None, :], axis=1)
            routes = jnp.concatenate([u(direct)[None], u(out) + onward])
            temperature = softness * radius / graph_module.RADIUS
            return -temperature * jax.nn.logsumexp(-routes / temperature) if softness else jnp.min(routes)
        return through
    graph_module.embedded_time = joined_legs
    print("legs: only to landmarks joined to the nearest one")
score = evaluation.make_scoring(config, environment, 50)
J, Jr, shown = jax.jit(lambda: score(learner.acting_policy(config, environment, nets)))()
true = jax.jit(jax.vmap(environment.true_steps, (0, None)))
classes = ["progress", "slow", "standing", "cycling", "toward a wall", "other"]
counts = {(c, near): 0 for c in classes for near in (False, True)}
unreached, record_left, arrived_steps, ideal, trapped = [], [], [], [], 0
for start, path, goal in zip(np.asarray(shown["start"]), np.asarray(shown["observations"]), np.asarray(shown["goal"])):
    path = np.concatenate([start[None], path])
    d = np.asarray(true(jnp.asarray(path), jnp.asarray(goal)))
    euclid = np.linalg.norm(path[:, :environment.action_dimensions] - goal[:environment.action_dimensions], axis=1) / environment.step_scale
    arrived = np.flatnonzero(d <= 1.0)
    end = arrived[0] if len(arrived) else len(path) - 1
    ideal.append(max(d[0] - 1, 0))
    if len(arrived):
        arrived_steps.append(arrived[0])
    else:
        unreached.append(d[-1]); record_left.append(d.min())
        trapped += d.min() > d[0] - 5  # never got 5 true steps nearer: held behind a wall
        per_run = {}
        for t in range(len(path) - 1):
            fall = d[t] - d[t + 1]
            moved = np.linalg.norm(path[t + 1, :environment.action_dimensions] - path[t, :environment.action_dimensions])
            k = ("progress" if fall >= 0.8 else "slow" if fall >= 0.3 else "standing" if moved < 0.05 else
                 "toward a wall" if euclid[t + 1] < euclid[t] - 0.3 else "other")
            per_run[k] = per_run.get(k, 0) + 1
        print(f"  unreached: start {d[0]:.1f} true steps ({euclid[0]:.1f} straight), record {d.min():.1f} at step "
              f"{int(d.argmin())}, end {d[-1]:.1f}; {per_run}")
    for t in range(end):
        moved = np.linalg.norm(path[t + 1, :environment.action_dimensions] - path[t, :environment.action_dimensions])
        fall = d[t] - d[t + 1]
        near = d[t] <= 3
        if fall >= 0.8:
            c = "progress"
        elif fall >= 0.3:
            c = "slow"
        elif moved < 0.05:
            c = "standing"
        elif t >= 1 and np.linalg.norm(path[t + 1, :2] - path[t - 1, :2]) < 0.02:
            c = "cycling"
        elif euclid[t + 1] < euclid[t] - 0.3:
            c = "toward a wall"
        else:
            c = "other"
        counts[(c, near)] += 1
total = sum(counts.values())
print(f"{RUN} member {MEMBER} at {AT} {changes or ''}: J {float(J):.3f} J^record {float(Jr):.3f}; 50 runs, {len(arrived_steps)} arrive, {trapped} trapped "
      f"(mean step {np.mean(arrived_steps) if arrived_steps else float('nan'):.1f}, ideal mean {np.mean(ideal):.1f})")
for c in classes:
    far, near = counts[(c, False)], counts[(c, True)]
    print(f"  {c:14s} far {far:4d} near {near:4d}  ({(far + near) / total:.2f} of {total} steps before arrival)")
if unreached:
    print(f"  never within a step: {len(unreached)} runs; true steps left at the end, mean {np.mean(unreached):.1f}; "
          f"at their record {np.mean(record_left):.1f}; their starts' true steps")
