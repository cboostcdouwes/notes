"""K6f, for the lead's finding 401: does the learned step model leak through the door and the walls?

For each run's stored step model at its last evaluation (layout-01 with the door):
- door steps: states within half a unit right of the door's line, inside its span, actions within 60 degrees of
  straight left; the true step stops on the line. Error of the predicted landing (in steps) and the share
  predicted past the line (x below the line by more than 0.02).
- wall steps: random free states and actions whose true step is cut short by a wall (travel under 0.9 of a full
  aimed move); error of the predicted landing, and the share predicted farther along the aim than the wall allows
  by more than a tenth of a step.
- free steps: the rest, error only.
"""
import sys
from pathlib import Path

import jax
import jax.numpy as jnp
import numpy as np

from gcrl import runs, step_model
from gcrl.checks import config_of
from gcrl.environment import maze_params
from gcrl.training import environment_of
from gcrl_maze import door

ROOT = Path("/home/cboost/Cboost/Experiments/multivariate-gaussian-interpolation")
RUNS = sys.argv[1].split(",") if len(sys.argv) > 1 else ["20261128-231918-one-way-door-now",
                                                         "20261128-235405-door-model-fourier"]
key = jax.random.PRNGKey(3)
for run in RUNS:
    record = next(found for found in runs.records(ROOT) if found["id"] == runs.known(ROOT, run))
    config = config_of(record)
    env = environment_of(record["layout"], config)
    params = maze_params(record["layout"], config.step_length, config.max_steps)
    maze, L = params.maze, params.step_length
    one_way = door.make(maze)
    folder = runs.tier_folder(ROOT, "large", runs.with_outputs(ROOT, record)) / "networks"
    last = sorted(int(file.stem) for file in folder.glob("*.npz"))[-1]
    with np.load(folder / f"{last:07d}.npz") as arrays:
        stored = runs.networks_from(dict(arrays))
    model = [(jnp.asarray(w[0]), jnp.asarray(b[0])) for w, b in stored["model"]]
    predicted = step_model.after(config, env)
    predict = jax.jit(jax.vmap(lambda s, a: predicted(model, s, a)))
    true = jax.jit(jax.vmap(lambda s, a: door.move(maze, one_way, s, a, L)))

    k1, k2, k3, k4 = jax.random.split(key, 4)
    n = 2000
    xs = one_way.at + 0.5 * jax.random.uniform(k1, (n,))
    ys = one_way.low + (one_way.high - one_way.low) * jax.random.uniform(k2, (n,))
    states = jnp.stack([xs, ys], -1)
    angles = jnp.pi + jnp.radians(60) * (2 * jax.random.uniform(k3, (n,)) - 1)
    acts = jnp.stack([jnp.cos(angles), jnp.sin(angles)], -1)
    guess, truth = np.asarray(predict(states, acts)), np.asarray(true(states, acts))
    error = np.linalg.norm(guess - truth, axis=-1) / L
    past = guess[:, 0] < one_way.at - 0.02
    print(f"{run} at {last}: door steps: error {error.mean():.3f} steps (median {np.median(error):.3f}), "
          f"predicted past the line {past.mean():.2f}")

    free = jax.vmap(env.draw_goal)(jax.random.split(k4, 20000))
    angles = jax.random.uniform(jax.random.fold_in(k4, 1), (20000,), maxval=2 * jnp.pi)
    acts = jnp.stack([jnp.cos(angles), jnp.sin(angles)], -1)
    guess, truth = np.asarray(predict(free, acts)), np.asarray(true(free, acts))
    travel = np.linalg.norm(truth - np.asarray(free), axis=-1) / L
    cut = travel < 0.9
    along_guess = np.sum((guess - np.asarray(free)) * np.asarray(acts), -1) / L
    along_true = np.sum((truth - np.asarray(free)) * np.asarray(acts), -1) / L
    error = np.linalg.norm(guess - truth, axis=-1) / L
    leak = along_guess > along_true + 0.1
    print(f"  wall steps ({cut.sum()}): error {error[cut].mean():.3f}, predicted beyond the wall by > 0.1 step "
          f"{leak[cut].mean():.2f}; free steps: error {error[~cut].mean():.3f}", flush=True)
