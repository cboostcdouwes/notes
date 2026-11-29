import sys
import jax, numpy as np
import gcrl
from gcrl.environment import world
from gcrl.explorer import explore, steps_to
place = sys.argv[1]; seed = int(sys.argv[2]); steps = int(sys.argv[3]); rung = sys.argv[4]
env = world(place if place == "headwind" else f"layout-{int(place):02d}", 0.5, 0)
e = explore(env, jax.random.PRNGKey(seed), steps, rung)
print(place, seed, rung, "95%:", steps_to(e.seeing, 0.95), "100%:", steps_to(e.seeing, 1.0), "finished", e.finished,
      "tries", int(e.tried.sum()), "steps", len(e.actions))
pos = e.positions
for a, b in [(0, 500), (500, 1000), (1000, 2000), (2000, 4000), (4000, len(pos))]:
    seg = pos[a:b]
    if len(seg): print(a, b, "in corridor", np.mean(seg[:, 0] > 6).round(2), "tries", int(e.tried[a:b].sum()), "x mean", seg[:, 0].mean().round(2))
