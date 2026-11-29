"""Momentum's time to an area: does its consistency target ever lift it? On the run's own states and areas drawn as
evaluation draws them, by band of the true time V (value iteration, `momentum_truth.py`): the learned d(s), its
consistency target 1 + min over the 4 spread actions of d(m(s, a)) through the stored step model (as
`time_to_area` makes it), the same target with the true time in place of d (where the model leads), and the
hindsight bound pairs' truth against their bound k.

usage: momentum_targets.py RUN_ID
"""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import jax
import jax.numpy as jnp
import numpy as np

import momentum_truth as truth
from gcrl import runs, step_model, time_to_area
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
d = time_to_area.asker(config, environment)({name: nets[name] for name in time_to_area.NAMES})
after = step_model.after(config, environment)
model = lambda state, action: after(nets["model"], state, action)
seen = runs.experience(root, run)["position"][0, :, 0].astype(np.float32)
rng = np.random.default_rng(0)
goals = np.asarray(jax.vmap(environment.goal.draw_task)(jax.random.split(jax.random.PRNGKey(7), 60))[1])
rows = []
for number, g in enumerate(goals):
    V = np.asarray(truth.true_time(jnp.asarray(g, jnp.float32)))
    states = jnp.asarray(seen[rng.integers(0, len(seen), 400)])
    goal = jnp.asarray(g, jnp.float32)
    actions = spread(jax.random.PRNGKey(number), states.shape[0], config.model_consistency,
                     environment.action_dimensions)
    nexts = jax.vmap(jax.vmap(model, (None, 0)), (0, 0))(states, actions)  # (states, actions, observation)
    learned_next = jax.vmap(jax.vmap(lambda s: d(s, goal)))(nexts)
    cells_next = truth.cell_of(nexts[..., :2], nexts[..., 2:])
    true_next = jnp.asarray(V)[cells_next]
    here = np.asarray(jax.vmap(lambda s: d(s, goal))(states))
    target = np.asarray(1.0 + jnp.min(learned_next, axis=1))
    true_target = np.asarray(1.0 + jnp.min(true_next, axis=1))
    v = V[np.asarray(truth.cell_of(states[:, :2], states[:, 2:]))]
    best = jnp.argmin(true_next, axis=1)  # the action the truth would take among the 4
    picked = np.asarray(jnp.take_along_axis(learned_next, best[:, None], axis=1)[:, 0])
    bias = np.asarray(jnp.min(learned_next, axis=1)) - picked  # the min's own pull below the truth's choice
    rows.append(np.stack([here, target, true_target, v, bias], -1))
rows = np.concatenate(rows)
ok = np.isfinite(rows).all(1) & (rows[:, 3] > 0)
here, target, true_target, v, bias = rows[ok].T
scale = np.median(here[(v > 1) & (v <= 6)] / v[(v > 1) & (v <= 6)])
print(f"{run}: {ok.sum()} pairs, the learned time's scale {scale:.2f} (all below in true steps)")
for low, high in [(1, 3), (3, 6), (6, 10), (10, 20), (20, 60)]:
    pick = (v >= low) & (v < high)
    if pick.sum() > 10:
        print(f"  V {low}-{high}: n {pick.sum()}, d {np.median(here[pick]) / scale:.2f}, its target "
              f"{np.median(target[pick]) / scale:.2f} (target above d in {np.mean(target[pick] > here[pick]):.2f}, "
              f"median lift {np.median(target[pick] - here[pick]) / scale:.2f}), the target with V through the model "
              f"{np.median(true_target[pick]):.2f}, V {np.median(v[pick]):.2f}; min's pull below the truth's action "
              f"{np.mean(bias[pick]) / scale:.2f}")
