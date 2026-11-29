"""Card T1 aside: why the walked path crosses the one-way door backwards: list the walked steps that end left of the
door line from a start at or right of it, inside the door's span, and the door's own verdict on them."""
import sys

import gcrl  # noqa: F401

import jax.numpy as jnp
import numpy as np

from gcrl import checks, runs
from gcrl.environment import maze_params
from gcrl_maze import door

RUN = sys.argv[1] if len(sys.argv) > 1 else "20261128-233923-door-12k"
root = runs.repository(runs.working_tree())
record = next(found for found in runs.records(root) if found["id"] == runs.known(root, RUN))
config = checks.config_of(record)
params = maze_params(record["layout"], config.step_length, config.max_steps)
one_way = door.make(params.maze)
found = runs.experience(root, RUN)
p = found["position"][0, :, 0].astype(np.float64)
a, b = p[:-1], p[1:]
band = (np.minimum(a[:, 1], b[:, 1]) <= one_way.high + 0.5) & (np.maximum(a[:, 1], b[:, 1]) >= one_way.low - 0.5)
left_from = band & (a[:, 0] >= one_way.at) & (b[:, 0] < one_way.at)
print(f"door at {one_way.at}, span {one_way.low}-{one_way.high}; walked steps from x >= door to x < door near it: {left_from.sum()}")
for t in np.flatnonzero(left_from)[:12]:
    print(f"  t {t}: {np.round(a[t], 4)} -> {np.round(b[t], 4)}; wrong_way {bool(door.wrong_way(one_way, jnp.asarray(a[t]), jnp.asarray(b[t])))}")
on = np.isclose(p[:, 0], one_way.at, atol=1e-4) & (p[:, 1] >= one_way.low) & (p[:, 1] <= one_way.high)
print(f"positions on the line: {on.sum()}; next step goes left in {np.sum(on[:-1] & (b[:, 0] < one_way.at - 1e-4))}")
