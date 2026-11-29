"""Card T4: why acting over the cell time cycles at the goal on layout-01. For the evaluation runs that cycle with
routes through cells: T at the goal itself, the least T on a grid of 0.05 around the goal (within 1 unit) and where it
is, T and the true time at the positions of the cycle, and the as-trained smooth graph time at the same places.

    systemd-run --user --scope -p MemoryMax=6G -p MemorySwapMax=0 uv run python <this file> RUN
"""
import sys
from dataclasses import replace

import gcrl  # noqa: F401

import jax
import jax.numpy as jnp
import numpy as np

from gcrl import checks, evaluation, graph, learner, runs, time_to_goal
from gcrl.training import environment_of

RUN = sys.argv[1]
root = runs.repository(runs.working_tree())
record = next(found for found in runs.records(root) if found["id"] == runs.known(root, RUN))
config = checks.config_of(record)
used = replace(config, graph_cells=0.5, graph_cells_routes="cells")
environment = environment_of(record["layout"], config)
folder = runs.tier_folder(root, "large", runs.with_outputs(root, record)) / "networks"
step = sorted(int(file.stem) for file in folder.glob("*.npz"))[-1]
with np.load(folder / f"{step:07d}.npz") as arrays:
    stored = runs.networks_from(dict(arrays))
networks = {key: [(jnp.asarray(w[0]), jnp.asarray(b[0])) for w, b in layers] for key, layers in stored.items()}
networks["cells"] = checks.recorded_cells(root, RUN, used, environment, networks, 0, step)
built, scale = graph.from_networks(networks)
embedding = time_to_goal.distance(config, environment).embedding
embed = lambda o: embedding(networks["time_to_goal"], o)
celled = jax.jit(jax.vmap(graph.searched_time(used, environment, embed, built, scale, networks["cells"]), (0, None)))
smooth = jax.jit(jax.vmap(graph.searched_time(config, environment, embed, built, scale), (0, None)))
true = jax.jit(jax.vmap(environment.true_steps, (0, None)))
score = evaluation.make_scoring(used, environment, checks.SHOWN_RUNS)
_, _, shown = jax.jit(lambda: score(learner.acting_policy(used, environment, networks)))()
starts, paths, goals = np.asarray(shown["start"]), np.asarray(shown["observations"]), np.asarray(shown["goal"])
offsets = np.stack(np.meshgrid(np.arange(-1, 1.001, 0.05), np.arange(-1, 1.001, 0.05)), -1).reshape(-1, 2)
keys = np.asarray(networks["cells"].keys)
shown_runs = 0
for index, (start, path, goal) in enumerate(zip(starts, paths, goals)):
    path = np.concatenate([start[None], path])[:, :2]
    cycles = [t for t in range(2, len(path)) if np.linalg.norm(path[t] - path[t - 2]) < 0.02
              and np.linalg.norm(path[t - 1] - path[t - 2]) > 0.05]
    if not cycles or shown_runs >= 6:
        continue
    shown_runs += 1
    g = jnp.asarray(goal)
    grid = jnp.asarray(goal[None] + offsets, jnp.float32)
    T = np.asarray(celled(grid, g)) / float(scale)
    best = int(np.argmin(T))
    walked_goal = int(np.asarray(graph.cell_keys(g, 0.25, 2))) in set(keys.tolist())
    t = cycles[0]
    around = jnp.asarray(path[t - 2:t + 1], jnp.float32)
    print(f"run {index}: goal {np.round(goal, 2)} (cell walked {walked_goal}); T at goal {float(celled(g[None], g)[0]) / float(scale):.2f}, "
          f"least on the grid {T[best]:.2f} at offset {np.round(offsets[best], 2)}; cycle at step {t}: positions "
          f"{np.round(path[t - 2:t + 1], 2).tolist()}, true {np.round(np.asarray(true(around, g)), 2).tolist()}, "
          f"cells T {np.round(np.asarray(celled(around, g)) / float(scale), 2).tolist()}, smooth T "
          f"{np.round(np.asarray(smooth(around, g)) / float(scale), 2).tolist()}", flush=True)
