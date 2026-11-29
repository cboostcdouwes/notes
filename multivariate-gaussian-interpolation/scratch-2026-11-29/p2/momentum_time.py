"""A run's learned time to an area against the plain world's true time to it, by band of the true time: at rest the
true time under momentum lies between the plain time and about the plain time plus 3 (accelerating from rest takes 3
steps more than a full-speed start, braking is not asked of an area). Prints the median learned / plain by band."""
import sys
import jax, jax.numpy as jnp, numpy as np
import gcrl
from gcrl import runs, time_to_area
from gcrl.checks import config_of
from gcrl.training import environment_of
from gcrl.environment import world

run = sys.argv[1]
root = runs.repository(runs.working_tree())
record = next(r for r in runs.records(root) if r["id"] == runs.known(root, run))
config = config_of(record)
env = environment_of(record["layout"], config)
plain = world(record["layout"], config.step_length, 0, goal_map="position")
folder = runs.tier_folder(root, "large", runs.with_outputs(root, record)) / "networks"
with np.load(sorted(folder.glob("*.npz"))[-1]) as arrays:
    stored = runs.networks_from(dict(arrays))
towers = {name: [(jnp.asarray(w[0]), jnp.asarray(b[0])) for w, b in stored[name]] for name in time_to_area.NAMES}
learned = time_to_area.asker(config, env)(towers)
n = 600
tasks = jax.vmap(env.goal.draw_task)(jax.random.split(jax.random.PRNGKey(1), n))
starts, goals = tasks
observations = jax.vmap(env.observe)(starts)  # at rest for momentum: velocity 0
positions = observations[:, :2]
L = np.asarray(jax.jit(jax.vmap(learned))(observations, goals))
T = np.asarray(jax.jit(lambda p, g: jax.lax.map(lambda pg: plain.goal.true_steps(*pg), (p, g), batch_size=20))(positions, goals))
scale = float(np.median(L[(T > 1) & (T < 6)] / T[(T > 1) & (T < 6)]))
print(run, "scale (median learned / plain over 1 to 6 steps)", round(scale, 2))
for low, high in [(1, 3), (3, 6), (6, 10), (10, 15), (15, 20), (20, 30), (30, 60)]:
    pick = (T >= low) & (T < high)
    if pick.sum() > 5:
        print(f"plain {low}-{high}: n {pick.sum()}, learned/plain {np.median(L[pick] / T[pick]):.2f}, "
              f"(learned/scale - plain) {np.median(L[pick] / scale - T[pick]):.2f}")
if env.observation_low.shape[0] == 4:  # momentum: how the learned time weighs the velocity
    far = (T > 6) & (T < 20)
    way = goals[:, :2] - positions
    way = way / jnp.linalg.norm(way, axis=-1, keepdims=True)
    for name, v in [("toward the goal at full speed", way), ("away at full speed", -way),
                    ("across at full speed", jnp.stack([-way[:, 1], way[:, 0]], -1)), ("toward at half speed", 0.5 * way)]:
        moving = jnp.concatenate([positions, v], axis=-1)
        Lv = np.asarray(jax.jit(jax.vmap(learned))(moving, goals))
        print(f"{name}: learned minus at rest, median over plain 6-20: {np.median((Lv - L)[far]) / scale:.2f} steps")
