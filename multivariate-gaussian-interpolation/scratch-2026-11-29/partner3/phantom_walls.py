"""K6f-03 seed 1: did the Fourier step model stop exploring by seeing walls where there are none?

For fresh free states and actions whose true step is a full one (no wall), the share the stored step model
predicts to move under 0.7 of a step ("phantom walls"), split by whether the state lies within one unit of the
experience (seen) or not (unseen), at every stored evaluation; with the plain model's runs for comparison."""
import sys
from pathlib import Path

import jax
import jax.numpy as jnp
import numpy as np

from gcrl import runs, step_model
from gcrl.checks import config_of
from gcrl.training import environment_of

ROOT = Path("/home/cboost/Cboost/Experiments/multivariate-gaussian-interpolation")
for run in sys.argv[1].split(","):
    record = next(found for found in runs.records(ROOT) if found["id"] == runs.known(ROOT, run))
    config = config_of(record)
    env = environment_of(record["layout"], config)
    scale = float(env.step_scale)
    found = runs.experience(ROOT, run)
    visited = found["position"][0, :, 0]
    key = jax.random.PRNGKey(5)
    free = jax.vmap(env.draw_goal)(jax.random.split(key, 6000))
    angles = jax.random.uniform(jax.random.fold_in(key, 1), (6000,), maxval=2 * jnp.pi)
    acts = jnp.stack([jnp.cos(angles), jnp.sin(angles)], -1)
    truth = np.asarray(jax.jit(jax.vmap(env.true_step))(free, acts))
    full = np.linalg.norm(truth - np.asarray(free), axis=-1) / scale > 0.99
    folder = runs.tier_folder(ROOT, "large", runs.with_outputs(ROOT, record)) / "networks"
    after = step_model.after(config, env)
    steps_at = sorted(int(file.stem) for file in folder.glob("*.npz"))
    curve = runs.curves(ROOT, run)
    for at in steps_at[2:]:
        with np.load(folder / f"{at:07d}.npz") as arrays:
            stored = runs.networks_from(dict(arrays))
        model = [(jnp.asarray(w[0]), jnp.asarray(b[0])) for w, b in stored["model"]]
        seen_by_then = visited[:at]
        nearest = np.min(np.linalg.norm(np.asarray(free)[:, None, :2] - seen_by_then[None, ::4, :2], axis=-1), axis=1)
        seen = nearest <= 1.0
        guess = np.asarray(jax.jit(jax.vmap(lambda s, a: after(model, s, a)))(free, acts))
        short = np.linalg.norm(guess - np.asarray(free), axis=-1) / scale < 0.7
        print(f"{run} at {at}: phantom walls seen {short[full & seen].mean():.3f} ({(full & seen).sum()}), "
              f"unseen {short[full & ~seen].mean() if (full & ~seen).any() else float('nan'):.3f} "
              f"({(full & ~seen).sum()})", flush=True)
