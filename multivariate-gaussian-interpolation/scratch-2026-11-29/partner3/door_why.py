"""K6: why the learned time never learned the one-way door (layout-01's door: the line x = 5.5, y in [7, 8],
crossed rightwards only).

1. Experience: crossings rightwards, steps that a wrong-way crossing stopped on the line, time spent near the door.
2. The step model at the door: points just right of the line, action leftwards: predicted against true.
3. The learned time across the door: from a point just right to points left of the line, learned, the door's and the
   plain maze's times; and the consistency target 1 + min_a d(m(s, a), g) with the learned and the true step.
"""
import sys
from pathlib import Path

import jax
import jax.numpy as jnp
import numpy as np

from gcrl import runs, step_model, time_to_goal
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
AT, LOW, HIGH = one_way.at, one_way.low, one_way.high

found = runs.experience(ROOT, RUN)
position = found["position"][0, :, 0]
after = np.roll(position, -1, axis=0)[:-1]
before = position[:-1]
in_span = lambda p: (p[:, 1] >= LOW) & (p[:, 1] <= HIGH)
right = (before[:, 0] < AT) & (after[:, 0] >= AT) & in_span(before)
on_line = np.isclose(after[:, 0], AT, atol=1e-4) & (before[:, 0] >= AT) & in_span(after)
near = (np.abs(before[:, 0] - AT) < 1.0) & in_span(before)
print(f"{RUN}: {len(before)} steps; rightward crossings {right.sum()} (at steps {np.flatnonzero(right)[:10]}); "
      f"stopped on the line {on_line.sum()}; within 1 unit of the door {near.sum()}")
print(f"steps with x > {AT} in the door's band {np.sum((before[:, 0] > AT) & (before[:, 0] < AT + 1) & in_span(before))}, "
      f"x < {AT}: {np.sum((before[:, 0] < AT) & (before[:, 0] > AT - 1) & in_span(before))}")

folder = runs.tier_folder(ROOT, "large", runs.with_outputs(ROOT, record)) / "networks"
last = sorted(int(file.stem) for file in folder.glob("*.npz"))[-1]
with np.load(folder / f"{last:07d}.npz") as arrays:
    stored = runs.networks_from(dict(arrays))
networks = {key: [(jnp.asarray(w[0]), jnp.asarray(b[0])) for w, b in layers] for key, layers in stored.items()}
pair = time_to_goal.distance(config, env).pair
predicted = step_model.after(config, env)
own_time = jax.jit(lambda s, g: pair(networks["time_to_goal"], s, g))
true_step = jax.jit(lambda s, a: door.move(maze, one_way, s, a, L))
own_step = jax.jit(lambda s, a: predicted(networks["model"], s, a)) if "model" in networks else true_step  # exact step
door_time = jax.jit(lambda s, g: door.distance(maze, one_way, s, g) / L)
plain_time = jax.jit(lambda s, g: geodesic(maze, s, g)[0] / L)

print("\nstep model, action straight left (-1, 0), from points right of the line:")
for x in (AT + 0.05, AT + 0.2, AT + 0.45):
    for y in (LOW + 0.25, (LOW + HIGH) / 2, HIGH - 0.25):
        s = jnp.array([x, y])
        print(f"  from ({x:.2f}, {y:.2f}): learned {np.round(np.asarray(own_step(s, jnp.array([-1.0, 0.0]))), 3)}, "
              f"true {np.round(np.asarray(true_step(s, jnp.array([-1.0, 0.0]))), 3)}")

angles = jnp.linspace(0, 2 * jnp.pi, 64, endpoint=False)
around = jnp.stack([jnp.cos(angles), jnp.sin(angles)], -1)


def target(time, step, s, g):
    return 1 + jnp.min(jax.vmap(lambda a: time(step(s, a), g))(around))


print("\nacross the door, from just right of it (s) to points left of it (g):")
s = jnp.array([AT + 0.25, (LOW + HIGH) / 2])
for dx in (0.25, 0.5, 1.0, 2.0):
    g = jnp.array([AT - dx, (LOW + HIGH) / 2])
    print(f"  g {dx} left: learned {float(own_time(s, g)):.2f}, door {float(door_time(s, g)):.2f}, plain {float(plain_time(s, g)):.2f};"
          f" back (g to s) learned {float(own_time(g, s)):.2f}, true {float(door_time(g, s)):.2f};"
          f" target learned step {float(target(own_time, own_step, s, g)):.2f}, true step {float(target(own_time, true_step, s, g)):.2f}")
