"""embedded-blob, layout-01, 4,000 steps: where the acting fails near goals (J 0.22 against J^record 0.045).

For each run's final networks (seed 0), against the plain maze's:
1. The 50 shown evaluation runs, by true steps to the goal: the closest approach, the end, and how many came within
   a step and ended farther than one.
2. The learned time against the true time on 4,000 task pairs, binned by true steps: mean, spread, and the share of
   pairs a bin apart that it orders rightly.
3. The step model: the readback of its predicted image against the true next position, over 2,000 random states
   and actions, by true steps to the nearest... (plain: the predicted position)."""
import sys
from pathlib import Path

import jax
import jax.numpy as jnp
import numpy as np

from gcrl import evaluation, learner, runs, step_model, time_to_goal
from gcrl.checks import config_of
from gcrl.training import environment_of

ROOT = Path("/home/cboost/Cboost/Experiments/multivariate-gaussian-interpolation")
KEY = jax.random.PRNGKey(5)
BINS = [0, 1, 2, 4, 8, 16, 60]

for run in sys.argv[1].split(","):
    record = next(f for f in runs.records(ROOT) if f["id"] == runs.known(ROOT, run))
    config = config_of(record)
    env = environment_of(record["layout"], config)
    folder = runs.tier_folder(ROOT, "large", runs.with_outputs(ROOT, record)) / "networks"
    last = sorted(int(file.stem) for file in folder.glob("*.npz"))[-1]
    with np.load(folder / f"{last:07d}.npz") as arrays:
        stored = runs.networks_from(dict(arrays))
    nets = {k: [(jnp.asarray(w[0]), jnp.asarray(b[0])) for w, b in v] for k, v in stored.items()}
    L = float(env.step_scale)
    position = jax.jit(jax.vmap(env.observed_position))
    steps_to = jax.jit(jax.vmap(env.true_steps))

    score = evaluation.make_scoring(config, env, shown=50)
    J, Jr, shown = jax.jit(lambda: score(learner.acting_policy(config, env, nets)))()
    paths, goals = jnp.asarray(shown["observations"]), jnp.asarray(shown["goal"])
    runs_n, T = paths.shape[:2]
    remaining = np.asarray(steps_to(paths.reshape(runs_n * T, -1), jnp.repeat(goals, T, axis=0))).reshape(runs_n, T)
    start_steps = np.asarray(steps_to(jnp.asarray(shown["start"]), goals))
    closest, end = remaining.min(axis=1), remaining[:, -1]
    print(f"\n{run} at {last} (seed 0): J {float(J):.3f} J^record {float(Jr):.3f}; shown runs {runs_n} of {T} steps")
    print(f"  start steps median {np.median(start_steps):.1f}; closest approach median {np.median(closest):.2f}, "
          f"end median {np.median(end):.2f}")
    print(f"  came within 1 step {np.mean(closest < 1):.2f}; of those ended beyond 1 step "
          f"{np.mean(end[closest < 1] > 1) if np.any(closest < 1) else float('nan'):.2f}; "
          f"never within 3 steps {np.mean(closest > 3):.2f}; ended within 0.1 {np.mean(end < 0.1):.2f}")
    first_near = np.where(closest < 1, np.argmax(remaining < 1, axis=1), -1)
    print(f"  of runs within 1 step: steps there after first arriving, mean "
          f"{np.mean([np.mean(remaining[k, first_near[k]:] < 1) for k in range(runs_n) if first_near[k] >= 0]):.2f}")

    pair = time_to_goal.distance(config, env).pair
    own_time = jax.jit(jax.vmap(lambda s, g: pair(nets["time_to_goal"], s, g)))
    starts, goal_obs = jax.vmap(env.draw_task)(jax.random.split(KEY, 4000))
    start_obs = jax.vmap(env.observe)(starts)
    truth = np.asarray(steps_to(start_obs, goal_obs))
    learned = np.asarray(own_time(start_obs, goal_obs))
    which = np.digitize(truth, BINS) - 1
    print("  learned time by true steps (bin: mean, 10-90 %):")
    for b in range(len(BINS) - 1):
        m = which == b
        if m.sum() > 5:
            print(f"    {BINS[b]}-{BINS[b+1]} ({m.sum()}): {learned[m].mean():.2f}, "
                  f"{np.percentile(learned[m], 10):.2f}-{np.percentile(learned[m], 90):.2f}")
    a, b = np.random.default_rng(0).integers(0, 4000, (2, 20000))
    apart = np.abs(truth[a] - truth[b]) >= 2
    right = np.sign(learned[a] - learned[b]) == np.sign(truth[a] - truth[b])
    near = apart & (np.maximum(truth[a], truth[b]) < 8)
    print(f"  ordered rightly, pairs 2+ steps apart: all {right[apart].mean():.2f}, both under 8 steps "
          f"{right[near].mean():.2f}")

    if "model" in nets:
        predicted = step_model.after(config, env)
        keys = jax.random.split(jax.random.fold_in(KEY, 1), 2000)
        states = jax.vmap(lambda k: env.draw_task(k)[0])(keys)
        obs = jax.vmap(env.observe)(states)
        acts = jax.random.uniform(jax.random.fold_in(KEY, 2), (2000, 2), minval=-1, maxval=1)
        acts = acts / jnp.maximum(1.0, jnp.linalg.norm(acts, axis=-1, keepdims=True))
        guess = jax.vmap(lambda s, a: predicted(nets["model"], s, a))(obs, acts)
        true_next = jax.vmap(env.true_step)(obs, acts)
        err = np.linalg.norm(np.asarray(position(guess) - position(true_next)), axis=-1) / L
        moved = np.linalg.norm(np.asarray(position(true_next) - position(obs)), axis=-1) / L
        image = np.linalg.norm(np.asarray(guess - true_next), axis=-1) / np.maximum(
            np.linalg.norm(np.asarray(true_next - obs), axis=-1), 1e-9)
        print(f"  step model: position error median {np.median(err):.3f} steps (90 % {np.percentile(err, 90):.3f}), "
              f"true move median {np.median(moved):.2f}; image error / image change median {np.median(image):.2f}")
