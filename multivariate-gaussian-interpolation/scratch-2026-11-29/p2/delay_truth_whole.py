"""(Whole steps: the plain time into the area rounded up, as a learner that counts steps sees it.) Delay 2 with own actions 2 and areas: the learned time to an area against the true one on the run's own states.
The truth is exact: the two queued actions move the agent whatever it does now (entering the area on the way counts),
and from where they leave it the plain maze's time into the area. Per member, by band of the true time: median
learned / scale / true. Areas drawn as evaluation draws them.

usage: delay_truth.py RUN_ID"""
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
k = config.own_actions
folder = runs.tier_folder(root, "large", runs.with_outputs(root, record)) / "networks"
with np.load(sorted(folder.glob("*.npz"))[-1]) as arrays:
    stored = runs.networks_from(dict(arrays))
seen = runs.experience(root, run)["position"]  # (members, steps, environments, observation)
goals_all = np.asarray(jax.vmap(env.goal.draw_task)(jax.random.split(jax.random.PRNGKey(7), 300))[1])


def true_time(observation, goal):
    position, queue = observation[:2], observation[2:].reshape(k, 2)

    def body(carry, action):
        pos, done, t = carry
        inside = plain.goal.true_steps(pos, goal) <= 0
        return (plain.true_step(pos, action), done | inside, t + jnp.where(done | inside, 0, 1)), None
    (pos, done, t), _ = jax.lax.scan(body, (position, jnp.asarray(False), jnp.asarray(0.0)), queue)
    return jnp.where(done, t, t + jnp.ceil(plain.goal.true_steps(pos, goal) - 1e-6))  # whole steps


true_batched = jax.jit(lambda o, g: jax.lax.map(lambda og: true_time(*og), (o, g), batch_size=50))
members = next(iter(stored.values()))[0][0].shape[0]
rng = np.random.default_rng(0)
for member in range(members):
    towers = {name: [(jnp.asarray(w[member]), jnp.asarray(b[member])) for w, b in stored[name]] for name in time_to_area.NAMES}
    learned = jax.jit(jax.vmap(time_to_area.asker(config, env)(towers)))
    states = seen[member, :, 0].astype(np.float32)
    pick = states[rng.integers(0, len(states), 6000)]
    goals = goals_all[rng.integers(0, len(goals_all), 6000)]
    L = np.asarray(learned(jnp.asarray(pick), jnp.asarray(goals)))
    T = np.asarray(true_batched(jnp.asarray(pick), jnp.asarray(goals, jnp.float32)))
    ok = np.isfinite(T) & (T > 0)
    scale = 1.0  # raw: the area time is in steps
    bands = []
    for low, high in [(1, 3), (3, 6), (6, 10), (10, 20), (20, 60)]:
        p = ok & (T >= low) & (T < high)
        bands.append(f"{low}-{high}: {np.median(L[p] / scale / T[p]):.2f} (n {p.sum()})")
    print(f"{run} member {member}: scale {scale:.2f}; learned / scale / true " + ", ".join(bands), flush=True)
