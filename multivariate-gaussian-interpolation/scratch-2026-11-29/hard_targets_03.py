"""Card I5, offline: what does variant (f)/(g)'s consistency term see on its hard pairs?

With the run's stored time-to-goal (last evaluation) and step model, on 20 batches drawn from the full recorded store as
the ring draws them: per valid state the k (4 and 16) other valid samples' goals with the least learned time; for
those pairs the share behind a wall (true >= 5 and >= 2 straight line), the share whose consistency target counts
(`counted_targets`: target >= 2 where actions move the observation), and target - d, overall and on the wall pairs,
the target through the stored step model and, on the wall pairs, also through the true step.

    systemd-run --user --scope -p MemoryMax=6G -p MemorySwapMax=0 uv run python <this file>
"""
import runpy
import sys
from pathlib import Path

here = Path(__file__).parent
sys.argv = [str(here / "replay_push_03.py"), "0", ""]
g = runpy.run_path(str(here / "replay_push_03.py"), run_name="replayed")

import jax
import jax.numpy as jnp
import numpy as np

from gcrl.time_to_goal import counted_targets

env, scale, encoder = g["environment"], float(g["scale"]), g["stored_encoder"]
embeddings, all_pairs, steps = g["embeddings"], g["all_pairs"], g["steps"]
targets_of, step = g["consistency_targets"], g["step_of"](g["learned"]["step_model"])


def one(key, k):
    batch = g["batch_of"](jax.random.fold_in(key, 0), g["written_total"])
    positions, goals, valid = batch.observations, batch.goals, batch.weights > 0
    here_, there = embeddings(encoder, positions), embeddings(encoder, goals)
    d = jax.lax.map(lambda row: all_pairs(row[None], there)[0], here_, batch_size=16)
    excluded = jnp.eye(positions.shape[0], dtype=bool) | ~valid[None, :]
    _, hardest = jax.lax.top_k(-jnp.where(excluded, jnp.inf, d), k)
    hard_goals = goals[hardest]  # (n, k, 2)
    target = jax.lax.map(lambda j: targets_of(encoder, step, positions, [hard_goals[:, j]],
                                              jax.random.fold_in(key, 1 + j))[0], jnp.arange(k)).T
    true_target = jax.lax.map(lambda j: targets_of(encoder, env.true_step, positions, [hard_goals[:, j]],
                                                   jax.random.fold_in(key, 1 + j))[0], jnp.arange(k)).T
    dd = jnp.take_along_axis(d, hardest, axis=1)
    true = jax.lax.map(lambda pair: env.true_steps(*pair), (jnp.repeat(positions, k, axis=0),
                                                            hard_goals.reshape(-1, 2)), batch_size=256).reshape(-1, k)
    line = jnp.linalg.norm(positions[:, None] - hard_goals, axis=-1) / scale
    return valid, dd, target, true, line, true_target


jitted = jax.jit(one, static_argnums=1)
for k in (4, 16):
    rows = [jitted(jax.random.PRNGKey(100 + i), k) for i in range(20)]
    valid, dd, target, true, line, true_target = (np.concatenate([np.asarray(r[i]) for r in rows]) for i in range(6))
    keep = np.repeat(valid[:, None], k, axis=1)
    dd, target, true, line, true_target = dd[keep], target[keep], true[keep], line[keep], true_target[keep]
    behind = (true >= 5) & (true >= 2 * line)
    counted = np.asarray(counted_targets(jnp.asarray(target), env.moves_observation))
    print(f"k {k}: pairs {len(dd)}; learned d median {np.median(dd):.2f}, true median {np.median(true):.2f}; behind a wall "
          f"{behind.mean():.4f}; target counted {counted.mean():.4f}; counted and behind a wall "
          f"{(counted & behind).mean():.4f}; target - d median {np.median(target - dd):+.3f}, on counted pairs "
          f"{np.median((target - dd)[counted]) if counted.any() else float('nan'):+.3f}, on wall pairs "
          f"{np.median((target - dd)[behind]) if behind.any() else float('nan'):+.3f} (true/d there "
          f"{np.median(true[behind] / dd[behind]) if behind.any() else float('nan'):.1f}); with the true step in the target: on "
          f"wall pairs target - d median {np.median((true_target - dd)[behind]):+.3f}, share above d + 0.5 "
          f"{np.mean((true_target - dd)[behind] > 0.5):.3f}; with the model, share above d + 0.5 "
          f"{np.mean((target - dd)[behind] > 0.5):.3f}; wall pairs' d median {np.median(dd[behind]):.2f}, straight line "
          f"{np.median(line[behind]):.2f}, true {np.median(true[behind]):.1f}", flush=True)
