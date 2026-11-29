"""K6: the one-way door's floor and where the learned agent loses.

On the door run's evaluation tasks (layout-01, 50 runs): search with the door's true time (`door.distance` over a
step length) and true step (`door.move`); then the stored networks with each truth swapped in, plain search and as
trained. Also the learned time against the true one on pairs whose shortest path differs with the door (the door's
time over the plain maze's by more than 2 steps) and pairs where it does not.
"""
import sys
from pathlib import Path

import jax
import jax.numpy as jnp
import numpy as np

from gcrl import evaluation, learner, runs, step_model, time_to_goal
from gcrl.actions import searcher
from gcrl.checks import config_of
from gcrl.environment import maze_params, world
from gcrl.training import environment_of
from gcrl_maze import door
from gcrl_maze.geometry import geodesic

ROOT = Path("/home/cboost/Cboost/Experiments/multivariate-gaussian-interpolation")
RUN = sys.argv[1] if len(sys.argv) > 1 else "20261128-231918-one-way-door-now"
AT = int(sys.argv[2]) if len(sys.argv) > 2 else None
record = next(found for found in runs.records(ROOT) if found["id"] == runs.known(ROOT, RUN))
config = config_of(record)
env = environment_of(record["layout"], config)
params = maze_params(record["layout"], config.step_length, config.max_steps)
maze, length = params.maze, params.step_length
one_way = door.make(maze)
print(RUN, "door", one_way[:4])
true_time = lambda o, g: door.distance(maze, one_way, o[:2], g[:2]) / length
true_step = lambda o, a: door.move(maze, one_way, o[:2], a, length)
plain_time = lambda o, g: geodesic(maze, o[:2], g[:2])[0] / length
scale = env.step_scale
score = evaluation.make_scoring(config, env)

J, Jr = jax.jit(lambda: score(searcher(true_time, true_step, scale, 64, True, 1)))()
print(f"door true time + true step: J {float(J):.4f} J^record {float(Jr):.4f}")
J, Jr = jax.jit(lambda: score(searcher(plain_time, true_step, scale, 64, True, 1)))()
print(f"plain maze's time (door ignored) + true step: J {float(J):.4f} J^record {float(Jr):.4f}")

folder = runs.tier_folder(ROOT, "large", runs.with_outputs(ROOT, record)) / "networks"
stored_at = sorted(int(file.stem) for file in folder.glob("*.npz"))
at = AT or stored_at[-1]
with np.load(folder / f"{at:07d}.npz") as arrays:
    stored = runs.networks_from(dict(arrays))
networks = {key: [(jnp.asarray(w[0]), jnp.asarray(b[0])) for w, b in layers] for key, layers in stored.items()}
pair = time_to_goal.distance(config, env).pair
predicted = step_model.after(config, env)
own_time = lambda s, g: pair(networks["time_to_goal"], s, g)
own_step = lambda s, a: predicted(networks["model"], s, a)
for label, t, m in (("learned time + learned step", own_time, own_step), ("true time + learned step", true_time, own_step),
                    ("learned time + true step", own_time, true_step)):
    J, Jr = jax.jit(lambda: score(searcher(t, m, scale, 64, True, 1)))()
    print(f"step {at}: {label} (plain search): J {float(J):.4f} J^record {float(Jr):.4f}")
J, Jr = jax.jit(lambda: score(learner.acting_policy(config, env, networks)))()
print(f"step {at}: as trained (LRTA* and graph): J {float(J):.4f} J^record {float(Jr):.4f}")

# the learned time on pairs of free points
key = jax.random.PRNGKey(7)
starts, goals = jax.vmap(env.draw_task)(jax.random.split(key, 4000))
obs = jax.vmap(env.observe)(starts)
t_door = np.asarray(jax.jit(jax.vmap(true_time))(obs, goals))
t_plain = np.asarray(jax.jit(jax.vmap(plain_time))(obs, goals))
t_own = np.asarray(jax.jit(jax.vmap(own_time))(obs, goals))
graph_scale = float(np.median(t_own / np.maximum(t_door, 1e-6)))
print(f"learned / door time median {graph_scale:.3f}")
for name, chosen in (("door changes the path (> 2 steps)", t_door > t_plain + 2), ("door does not", t_door <= t_plain + 0.01)):
    if chosen.sum() == 0:
        continue
    ratio = t_own[chosen] / np.maximum(t_door[chosen], 1e-6)
    ratio_plain = t_own[chosen] / np.maximum(t_plain[chosen], 1e-6)
    print(f"{name}: {chosen.sum()} pairs, door time median {np.median(t_door[chosen]):.1f}, plain {np.median(t_plain[chosen]):.1f};"
          f" learned/door {np.median(ratio):.2f}, learned/plain {np.median(ratio_plain):.2f}, "
          f"corr with door {np.corrcoef(t_own[chosen], t_door[chosen])[0, 1]:.2f}, with plain {np.corrcoef(t_own[chosen], t_plain[chosen])[0, 1]:.2f}")
