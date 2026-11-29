"""A momentum run's stored step model against momentum's true step, on the run's own states with random full-length
actions: the error of the predicted position (in full steps) and velocity (in full-length actions), apart for steps in
open space and steps a wall cut short."""
import sys
import jax, jax.numpy as jnp, numpy as np
import gcrl
from gcrl import runs, step_model
from gcrl.checks import config_of
from gcrl.training import environment_of

run = sys.argv[1]
root = runs.repository(runs.working_tree())
record = next(r for r in runs.records(root) if r["id"] == runs.known(root, run))
config = config_of(record)
env = environment_of(record["layout"], config)
folder = runs.tier_folder(root, "large", runs.with_outputs(root, record)) / "networks"
with np.load(sorted(folder.glob("*.npz"))[-1]) as arrays:
    stored = runs.networks_from(dict(arrays))
nets = {key: [(jnp.asarray(w[0]), jnp.asarray(b[0])) for w, b in layers] for key, layers in stored.items()}
predicted = step_model.after(config, env)
predict = lambda state, action: predicted(nets["model"], state, action)
seen = runs.experience(root, run)["position"][0, :, 0].astype(np.float32)
rng = np.random.default_rng(0)
states = jnp.asarray(seen[rng.integers(0, len(seen), 20000)])
angles = rng.uniform(0, 2 * np.pi, 20000)
actions = jnp.asarray(np.stack([np.cos(angles), np.sin(angles)], -1), jnp.float32)
true = jax.jit(jax.vmap(env.true_step))(states, actions)
guess = jax.jit(jax.vmap(predict))(states, actions)
L = float(env.step_scale)
from gcrl.difficulties import MOMENTUM_GAIN, within_ball
meant = jax.vmap(lambda s, a: within_ball(s[2:] + MOMENTUM_GAIN * a))(states, actions)
cut = np.asarray(jnp.linalg.norm(true[:, 2:] - meant, axis=-1) > 0.02)
pos_err = np.asarray(jnp.linalg.norm(guess[:, :2] - true[:, :2], axis=-1)) / L
vel_err = np.asarray(jnp.linalg.norm(guess[:, 2:] - true[:, 2:], axis=-1))
speed = np.asarray(jnp.linalg.norm(states[:, 2:], axis=-1))
print(run, f"walls cut {cut.mean():.2f} of the steps")
for name, pick in (("open", ~cut), ("cut by a wall", cut)):
    print(f"  {name}: position error median {np.median(pos_err[pick]):.3f} steps (90 % {np.percentile(pos_err[pick], 90):.3f}), "
          f"velocity error median {np.median(vel_err[pick]):.3f} (90 % {np.percentile(vel_err[pick], 90):.3f})")
for low, high in ((0, 0.25), (0.25, 0.6), (0.6, 1.01)):
    pick = ~cut & (speed >= low) & (speed < high)
    print(f"  open, speed {low}-{high}: n {pick.sum()}, position {np.median(pos_err[pick]):.3f}, velocity {np.median(vel_err[pick]):.3f}")
