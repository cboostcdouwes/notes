"""Delay 2 with own actions 2 and areas: does the learned time to an area change with the queued actions as the true
time does? Per (position, area), 16 random queues: the learned and true times' spread over the queues and their
correlation; as a reference, the same over 16 positions one step around."""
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
last = sorted(folder.glob("*.npz"))[-1]
with np.load(last) as arrays:
    stored = runs.networks_from(dict(arrays))
towers = {name: [(jnp.asarray(w[0]), jnp.asarray(b[0])) for w, b in stored[name]] for name in time_to_area.NAMES}
learned = time_to_area.asker(config, env)(towers)
true_area = plain.goal.true_steps
step = plain.true_step
k = config.own_actions
key = jax.random.PRNGKey(0)
n_pairs, n_q = 300, 16
k1, k2, k3, k4 = jax.random.split(key, 4)
starts = jax.vmap(lambda kk: plain.draw_task(kk)[0])(jax.random.split(k1, n_pairs))
positions = jax.vmap(plain.observe)(starts)
# goals: areas drawn by the map's tasks
tasks = jax.vmap(env.goal.draw_task)(jax.random.split(k2, n_pairs))
goals = tasks[1]
angles = jax.random.uniform(k3, (n_pairs, n_q, k), maxval=2 * np.pi)
lengths = jax.random.uniform(k4, (n_pairs, n_q, k))
queues = jnp.stack([jnp.cos(angles), jnp.sin(angles)], -1) * lengths[..., None]
if len(sys.argv) > 2 and sys.argv[2] == "newest":  # only the newest action varies, as between search's candidates
    unit = jnp.stack([jnp.cos(angles), jnp.sin(angles)], -1)
    queues = jnp.concatenate([jnp.broadcast_to(queues[:, :1, :-1], queues[:, :, :-1].shape), unit[:, :, -1:]], axis=2)


def true_with_queue(position, queue, goal):
    def body(carry, action):
        pos, done, t = carry
        inside = true_area(pos, goal) <= 0
        nxt = step(pos, action)
        return (nxt, done | inside, t + jnp.where(done | inside, 0, 1)), None
    (pos, done, t), _ = jax.lax.scan(body, (position, jnp.asarray(False), jnp.asarray(0.0)), queue)
    return jnp.where(done, t, t + true_area(pos, goal))


def learned_with_queue(position, queue, goal):
    return learned(jnp.concatenate([position, queue.reshape(-1)]), goal)

L = jax.jit(jax.vmap(jax.vmap(learned_with_queue, (None, 0, None)), (0, 0, 0)))(positions, queues, goals)
T = jax.jit(jax.vmap(jax.vmap(true_with_queue, (None, 0, None)), (0, 0, 0)))(positions, queues, goals)
L, T = np.asarray(L), np.asarray(T)
ok = np.isfinite(T).all(1) & (T.min(1) > 0)
Lc, Tc = L[ok] - L[ok].mean(1, keepdims=True), T[ok] - T[ok].mean(1, keepdims=True)
print("pairs", ok.sum(), "true spread over queues", Tc.std(1).mean().round(3), "learned spread", Lc.std(1).mean().round(3))
print("correlation over queues (pooled)", np.corrcoef(Lc.ravel(), Tc.ravel())[0, 1].round(3))
print("learned vs true level: corr", np.corrcoef(L[ok].mean(1), T[ok].mean(1))[0, 1].round(3), "mean learned", L[ok].mean().round(2), "true", T[ok].mean().round(2))
