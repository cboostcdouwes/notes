"""Layout-01 at 820 steps: J above J^record with the Fourier step model. Per run as trained: the distance to the goal
(in steps) over the last 10 steps, and the model's landing error for the action straight at the goal from those
places (the true step lands on the goal from within a step)."""
import sys
from pathlib import Path
import jax, jax.numpy as jnp, numpy as np
from gcrl import evaluation, learner, runs, step_model
from gcrl.checks import config_of
from gcrl.training import environment_of

ROOT = Path("/home/cboost/Cboost/Experiments/multivariate-gaussian-interpolation")
AT = int(sys.argv[2]) if len(sys.argv) > 2 else 820
for run in sys.argv[1].split(","):
    record = next(f for f in runs.records(ROOT) if f["id"] == runs.known(ROOT, run))
    config = config_of(record)
    env = environment_of(record["layout"], config)
    folder = runs.tier_folder(ROOT, "large", runs.with_outputs(ROOT, record)) / "networks"
    with np.load(folder / f"{AT:07d}.npz") as arrays:
        stored = runs.networks_from(dict(arrays))
    nets = {k: [(jnp.asarray(w[0]), jnp.asarray(b[0])) for w, b in v] for k, v in stored.items()}
    score = evaluation.make_scoring(config, env, shown=50)
    J, Jr, shown = jax.jit(lambda: score(learner.acting_policy(config, env, nets)))()
    L = float(env.step_scale)
    paths, goals = np.asarray(shown["observations"]), np.asarray(shown["goal"])
    last = np.linalg.norm(paths[:, -10:] - goals[:, None], axis=-1) / L
    predicted = step_model.after(config, env)
    near = paths[:, -10:].reshape(-1, 2)
    toward = np.repeat(goals, 10, axis=0) - near
    act = toward / L / np.maximum(1.0, np.linalg.norm(toward / L, axis=-1, keepdims=True))
    guess = np.asarray(jax.vmap(lambda s, a: predicted(nets["model"], s, a))(jnp.asarray(near), jnp.asarray(act)))
    truth = np.asarray(jax.vmap(env.true_step)(jnp.asarray(near), jnp.asarray(act)))
    within = (last.reshape(-1) < 1.0)
    err = np.linalg.norm(guess - truth, axis=-1) / L
    print(f"{run} at {AT}: J {float(J):.3f} J^record {float(Jr):.3f}; last 10 steps: mean distance {last.mean():.2f} "
          f"steps, runs ending within 0.1 step {np.mean(last[:, -1] < 0.1):.2f}; model error of the straight action "
          f"within a step of the goal {err[within].mean():.3f}")
