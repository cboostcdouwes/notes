"""S1 offline: the learned step model corrected by the agent's own kept steps.

Where a kept step (s_i, a_i, s'_i) started within R_STATE full steps of the query state with an action within
R_ANGLE degrees of the query's and of about its length, the prediction is that step's landing moved with the start,
s'_i + (s - s_i), from the nearest such step (state distance plus action distance); elsewhere the model's. Measured:
the leak at the door and walls (`door_model_leak.py`'s measures, door runs only) and J^record as trained with the
corrected step in acting (search and LRTA*), on the stored networks and the run's whole experience.
"""
import sys
from pathlib import Path

import jax
import jax.numpy as jnp
import numpy as np

from gcrl import evaluation, learner, runs, step_model
from gcrl.checks import config_of
from gcrl.training import environment_of

ROOT = Path("/home/cboost/Cboost/Experiments/multivariate-gaussian-interpolation")
RUNS = sys.argv[1].split(",")
R_STATE, R_ANGLE = (float(v) for v in (sys.argv[2].split(",") if len(sys.argv) > 2 else ("0.25", "15")))


def corrected(model_step, starts, actions, landings, scale):
    cos_limit = np.cos(np.radians(R_ANGLE))
    unit = actions / jnp.maximum(jnp.linalg.norm(actions, axis=-1, keepdims=True), 1e-9)
    length = jnp.linalg.norm(actions, axis=-1)

    def step(s, a):
        guess = model_step(s, a)
        apart = jnp.linalg.norm(starts - s[None, :2], axis=-1) / scale
        a_len = jnp.linalg.norm(a)
        cos = unit @ (a / jnp.maximum(a_len, 1e-9))
        usable = (apart <= R_STATE) & (cos >= cos_limit) & (jnp.abs(length - jnp.minimum(a_len, 1.0)) < 0.25)
        rank = jnp.where(usable, apart + (1 - cos), jnp.inf)
        best = jnp.argmin(rank)
        moved = landings[best] + (s[:2] - starts[best])
        return jnp.where(jnp.isfinite(rank[best]), guess.at[:2].set(moved), guess)

    return step


for run in RUNS:
    record = next(found for found in runs.records(ROOT) if found["id"] == runs.known(ROOT, run))
    config = config_of(record)
    env = environment_of(record["layout"], config)
    scale = float(env.step_scale)
    folder = runs.tier_folder(ROOT, "large", runs.with_outputs(ROOT, record)) / "networks"
    last = sorted(int(file.stem) for file in folder.glob("*.npz"))[-1]
    with np.load(folder / f"{last:07d}.npz") as arrays:
        stored = runs.networks_from(dict(arrays))
    networks = {key: [(jnp.asarray(w[0]), jnp.asarray(b[0])) for w, b in layers] for key, layers in stored.items()}
    found = runs.experience(ROOT, run)
    position, action = found["position"][0, :, 0], found["action"][0, :, 0]
    resets = found["reset"][0, :, 0] if "reset" in found else np.zeros(len(position), bool)
    keep = ~resets[1:].astype(bool)
    starts, actions, landings = (jnp.asarray(x) for x in (position[:-1][keep], action[:-1][keep], position[1:][keep]))
    predicted = step_model.after(config, env)
    model_step = lambda s, a: predicted(networks["model"], s, a)
    fixed = corrected(model_step, starts, actions, landings, scale)
    score = evaluation.make_scoring(config, env)
    J, Jr = jax.jit(lambda: score(learner.acting_policy(config, env, networks)))()
    original = learner._step
    learner._step = lambda config_, environment_, networks_: fixed
    J2, Jr2 = jax.jit(lambda: score(learner.acting_policy(config, env, networks)))()
    learner._step = original
    print(f"{run} at {last} ({len(starts)} kept steps, radius {R_STATE} steps, {R_ANGLE} deg): as trained J "
          f"{float(J):.4f} J^record {float(Jr):.4f}; with the kept steps J {float(J2):.4f} J^record {float(Jr2):.4f}",
          flush=True)
    if env.true_step is not None:
        key = jax.random.PRNGKey(3)
        free = jax.vmap(env.draw_goal)(jax.random.split(key, 5000))
        angles = jax.random.uniform(jax.random.fold_in(key, 1), (5000,), maxval=2 * jnp.pi)
        acts = jnp.stack([jnp.cos(angles), jnp.sin(angles)], -1)
        truth = np.asarray(jax.jit(jax.vmap(env.true_step))(free, acts))
        cut = np.linalg.norm(truth - np.asarray(free), axis=-1) / scale < 0.9
        for name, step in (("model", model_step), ("with kept steps", fixed)):
            guess = np.asarray(jax.jit(jax.vmap(step))(free, acts))
            error = np.linalg.norm(guess - truth, axis=-1) / scale
            print(f"  {name}: cut steps ({cut.sum()}) error {error[cut].mean():.3f}, free steps {error[~cut].mean():.3f}",
                  flush=True)
