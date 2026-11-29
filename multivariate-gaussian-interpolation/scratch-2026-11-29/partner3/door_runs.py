"""K6: where the door's evaluation runs lose. Per run of the stored networks as trained (50 runs): whether the door
lengthens its task (door time over the plain maze's by more than 2 steps), its J^record, whether it came within
reach, and how many steps it spent within half a step of the door's line."""
import sys
from pathlib import Path

import jax
import jax.numpy as jnp
import numpy as np

from gcrl import evaluation, learner, runs
from gcrl.checks import config_of
from gcrl.environment import maze_params
from gcrl.training import environment_of
from gcrl_maze import door
from gcrl_maze.geometry import geodesic

ROOT = Path("/home/cboost/Cboost/Experiments/multivariate-gaussian-interpolation")
RUN = sys.argv[1] if len(sys.argv) > 1 else "20261128-231918-one-way-door-now"
record = next(found for found in runs.records(ROOT) if found["id"] == runs.known(ROOT, RUN))
config = config_of(record)
env = environment_of(record["layout"], config)
params = maze_params(record["layout"], config.step_length, config.max_steps)
maze, L = params.maze, params.step_length
one_way = door.make(maze)
folder = runs.tier_folder(ROOT, "large", runs.with_outputs(ROOT, record)) / "networks"
last = sorted(int(file.stem) for file in folder.glob("*.npz"))[-1]
with np.load(folder / f"{last:07d}.npz") as arrays:
    stored = runs.networks_from(dict(arrays))
networks = {key: [(jnp.asarray(w[0]), jnp.asarray(b[0])) for w, b in layers] for key, layers in stored.items()}
score = evaluation.make_scoring(config, env, shown=config.eval_runs)
J, Jr, shown = jax.jit(lambda: score(learner.acting_policy(config, env, networks)))()
starts, goals, paths = np.asarray(shown["start"]), np.asarray(shown["goal"]), np.asarray(shown["observations"])
door_t = np.asarray(jax.vmap(lambda s, g: door.distance(maze, one_way, s, g))(starts, goals)) / L
plain_t = np.asarray(jax.vmap(lambda s, g: geodesic(maze, s, g)[0])(starts, goals)) / L
lengthened = door_t > plain_t + 2
per_run = np.asarray(shown["shortfall_on_record"])
costs = np.asarray(jax.vmap(lambda path, g: jax.vmap(lambda p: door.distance(maze, one_way, p, g))(path))(
    jnp.asarray(paths), jnp.asarray(goals)))
reached = (costs <= L + 1e-6).any(axis=1)
near_line = (np.abs(paths[..., 0] - one_way.at) < L / 2) & (paths[..., 1] >= one_way.low) & (paths[..., 1] <= one_way.high)
print(f"{RUN} at {last}: J {float(J):.4f} J^record {float(Jr):.4f}")
for name, chosen in (("door lengthens the task", lengthened), ("it does not", ~lengthened)):
    print(f"{name}: {chosen.sum()} runs, their share of J^record {per_run[chosen].sum() / per_run.sum():.2f}, "
          f"mean {per_run[chosen].mean():.4f}, reached {reached[chosen].mean():.2f}, "
          f"steps by the door's line {near_line[chosen].sum(axis=1).mean():.1f} of {paths.shape[1]}")
for index in np.flatnonzero(lengthened):
    print(f"  run {index}: start {np.round(starts[index], 2)} goal {np.round(goals[index], 2)} door {door_t[index]:.1f} "
          f"plain {plain_t[index]:.1f}; J^record {per_run[index]:.3f}, reached {reached[index]}, by the line "
          f"{near_line[index].sum()}, closest {costs[index].min() / L:.1f} steps, end {np.round(paths[index, -1], 2)}")
