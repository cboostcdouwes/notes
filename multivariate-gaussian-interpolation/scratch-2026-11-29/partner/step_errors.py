"""Card L2: where the step model errs. For free states drawn as the evaluation draws starts and full-length actions in
16 directions, the model's predicted next position against the true step, split by whether the true step was cut
short by a wall (moved under 0.9 of a step) or not. Errors in steps."""
import sys
from pathlib import Path

import jax
import jax.numpy as jnp
import numpy as np

from gcrl import runs, step_model
from gcrl.checks import config_of
from gcrl.training import environment_of

ROOT = Path("/home/cboost/Cboost/Experiments/multivariate-gaussian-interpolation")
RUN = sys.argv[1]
record = next(r for r in runs.records(ROOT) if r["id"] == RUN)
config = config_of(record)
environment = environment_of(record["layout"], config)
folder = runs.tier_folder(ROOT, "large", runs.with_outputs(ROOT, record)) / "networks"
starts = jax.vmap(lambda k: environment.draw_task(k)[0])(jax.random.split(jax.random.PRNGKey(3), 2000))
states = jax.vmap(environment.observe)(starts)
angles = jnp.linspace(0, 2 * jnp.pi, 16, endpoint=False)
moves = jnp.stack([jnp.cos(angles), jnp.sin(angles)], 1)
true = jax.vmap(lambda s: jax.vmap(lambda a: environment.true_step(s, a))(moves))(states)
moved = np.linalg.norm(np.asarray(true - states[:, None]), axis=-1) / environment.step_scale
cut = moved < 0.9
for at in map(int, sys.argv[2:]):
    with np.load(folder / f"{at:07d}.npz") as arrays:
        stored = runs.networks_from(dict(arrays))
    nets = {k: [(jnp.asarray(w[0]), jnp.asarray(b[0])) for w, b in layers] for k, layers in stored.items()}
    predicted = step_model.after(config, environment)
    guess = jax.vmap(lambda s: jax.vmap(lambda a: predicted(nets["model"], s, a))(moves))(states)
    error = np.linalg.norm(np.asarray(guess - true), axis=-1) / environment.step_scale
    print(f"{RUN} at {at}: free moves error mean {error[~cut].mean():.3f} p90 {np.percentile(error[~cut], 90):.3f}; "
          f"moves cut by a wall ({cut.mean():.2f} of all) mean {error[cut].mean():.3f} p90 {np.percentile(error[cut], 90):.3f}")
