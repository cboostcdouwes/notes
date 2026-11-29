"""The time-to-goal's consistency target on a maze run: per band of the true time, the learned d(s, g), its target
1 + least d(m(s, a), g) over the spread actions and the straight one (as `time_to_goal` makes it, through the stored
step model), the same target with the true time through the model, and the min's pull: the least of the learned times
after the actions less the learned time after the action the truth would take among them. Pairs of the run's own
experience, the goal a later state of the same stream.

usage: maze_min_bias.py RUN_ID
"""
import sys

import jax
import jax.numpy as jnp
import numpy as np

import gcrl
from gcrl import runs, step_model, time_to_goal
from gcrl.actions import padded
from gcrl.checks import config_of
from gcrl.time_to_goal import spread
from gcrl.training import environment_of

run = sys.argv[1]
root = runs.repository(runs.working_tree())
record = next(r for r in runs.records(root) if r["id"] == runs.known(root, run))
config = config_of(record)
environment = environment_of(record["layout"], config)
folder = runs.tier_folder(root, "large", runs.with_outputs(root, record)) / "networks"
with np.load(sorted(folder.glob("*.npz"))[-1]) as arrays:
    stored = runs.networks_from(dict(arrays))
nets = {key: [(jnp.asarray(w[0]), jnp.asarray(b[0])) for w, b in layers] for key, layers in stored.items()}
pair = time_to_goal.distance(config, environment).pair
d = lambda s, g: pair(nets["time_to_goal"], s, g)
after = step_model.after(config, environment)
model = lambda state, action: after(nets["model"], state, action)
seen = runs.experience(root, run)["position"][0, :, 0].astype(np.float32)
rng = np.random.default_rng(0)
n = 4000
first = rng.integers(0, len(seen) - 2000, n)
states = jnp.asarray(seen[first])
goals = jnp.asarray(seen[first + rng.integers(1, 2000, n)])
true = jax.jit(lambda p, g: jax.lax.map(lambda pg: environment.true_steps(*pg), (p, g), batch_size=50))
around = spread(jax.random.PRNGKey(0), n, config.model_consistency, environment.action_dimensions)
toward = (goals - states)[..., :2] / environment.step_scale
straight = padded(toward / jnp.maximum(1.0, jnp.linalg.norm(toward, axis=-1, keepdims=True)),
                  environment.action_dimensions)
actions = jnp.concatenate([around, straight[:, None]], axis=1)
nexts = jax.jit(jax.vmap(jax.vmap(model, (None, 0)), (0, 0)))(states, actions)
k = actions.shape[1]
learned_next = np.asarray(jax.jit(jax.vmap(jax.vmap(d, (0, None)), (0, 0)))(nexts, goals))
true_next = np.asarray(true(nexts.reshape(-1, nexts.shape[-1]), jnp.repeat(goals, k, axis=0))).reshape(n, k)
here = np.asarray(jax.jit(jax.vmap(d))(states, goals))
v = np.asarray(true(states, goals))
target = 1 + learned_next.min(1)
true_target = 1 + true_next.min(1)
best = true_next.argmin(1)
bias = learned_next.min(1) - learned_next[np.arange(n), best]
ok = np.isfinite(v) & (v > 0)
scale = np.median(here[ok & (v <= 6)] / v[ok & (v <= 6)])
print(f"{run}: {ok.sum()} pairs, scale {scale:.2f} (below in true steps)")
for low, high in [(1, 3), (3, 6), (6, 10), (10, 20), (20, 40), (40, 80)]:
    pick = ok & (v >= low) & (v < high)
    if pick.sum() > 10:
        print(f"  V {low}-{high}: n {pick.sum()}, d {np.median(here[pick]) / scale:.2f}, target "
              f"{np.median(target[pick]) / scale:.2f} (lift {np.median(target[pick] - here[pick]) / scale:.2f}), "
              f"target with V through the model {np.median(true_target[pick]):.2f}, V {np.median(v[pick]):.2f}, "
              f"min's pull {np.mean(bias[pick]) / scale:.2f}")
