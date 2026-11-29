"""K6f-03 seed 1: in the stall (steps 1,314 to 2,284) the agent commands goals by the unseen cells and never gets
near them. For every 25th step there: the true time from its position to its commanded goal, the learned time and the
graph's time as the agent acts on them (stored networks at 2,284), and how far the agent moved over the next 25."""
import os
import sys
from pathlib import Path
import jax, jax.numpy as jnp, numpy as np
from gcrl import graph, runs, time_to_goal
from gcrl.checks import config_of
from gcrl.training import environment_of

MEMBER = int(os.environ.get("MEMBER", "0"))
ROOT = Path("/home/cboost/Cboost/Experiments/multivariate-gaussian-interpolation")
RUN = sys.argv[1] if len(sys.argv) > 1 else "20261129-002622-model-fourier-03-now-s1"
AT = int(sys.argv[2]) if len(sys.argv) > 2 else 2284
record = next(f for f in runs.records(ROOT) if f["id"] == runs.known(ROOT, RUN))
config = config_of(record)
env = environment_of(record["layout"], config)
found = runs.experience(ROOT, RUN)
position, goal = found["position"][MEMBER, :, 0], found["goal"][MEMBER, :, 0]
folder = runs.tier_folder(ROOT, "large", runs.with_outputs(ROOT, record)) / "networks"
with np.load(folder / f"{AT:07d}.npz") as arrays:
    stored = runs.networks_from(dict(arrays))
nets = {k: [(jnp.asarray(w[MEMBER]), jnp.asarray(b[MEMBER])) for w, b in v] for k, v in stored.items()}
built, scale = graph.from_networks(nets)
emb = time_to_goal.distance(config, env).embedding
T = graph.embedded_time(lambda o: emb(nets["time_to_goal"], o), time_to_goal.between, built, graph.RADIUS * scale,
                        smooth=config.graph_time == "smooth", softness=config.graph_softness,
                        untrusted_weight=config.graph_untrusted)
pair = time_to_goal.distance(config, env).pair
f = jax.jit(lambda s, g: (env.true_steps(s, g), pair(nets["time_to_goal"], s, g) / scale, T(s, g) / scale))
lo, hi = int(sys.argv[3]) if len(sys.argv) > 3 else 1314, AT
for t in range(lo, hi, 50):
    true, own, through = (float(x) for x in f(jnp.asarray(position[t]), jnp.asarray(goal[t])))
    moved = np.linalg.norm(position[t + 25] - position[t]) / float(env.step_scale)
    print(f"step {t}: at {np.round(position[t], 1)} goal {np.round(goal[t], 1)}: true {true:.1f}, learned {own:.1f}, "
          f"graph {through:.1f} (in learned steps over the scale); moved {moved:.1f} steps in the next 25")
