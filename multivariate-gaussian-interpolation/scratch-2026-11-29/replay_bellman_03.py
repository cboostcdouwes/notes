"""Card I5, offline: is the replayed time-to-goal consistent with its own one-step target where it is wrong?

Runs `replay_push_03.py` (variants a and c, 10,000 gradient steps) and, for its final encoders and the run's stored
one, on the held-out uniform pairs of 20-70 true steps behind a wall (true >= 5 and >= 2 straight line), compares
d(s, g) with the one-step target 1 + min_a d(step(s, a), g) over the searcher's 64 directions and the straight action
(`actions.candidates`), with the run's stored step model and with the true step. A d far below the true time but at
its own target is a self-consistent wrong fixed point on these pairs; a target well above d means the recursion would
raise it but has not.

    systemd-run --user --scope -p MemoryMax=6G -p MemorySwapMax=0 uv run python <this file>
"""
import runpy
import sys
from pathlib import Path

here = Path(__file__).parent
sys.argv = [str(here / "replay_push_03.py"), "10000", "ac"]
g = runpy.run_path(str(here / "replay_push_03.py"), run_name="replayed")

import jax
import jax.numpy as jnp
import numpy as np

from gcrl.actions import candidates

environment, asked, scale = g["environment"], g["asked"], g["scale"]
e_states, e_goals, e_true, e_behind = g["e_states"], g["e_goals"], g["e_true_np"], g["e_behind"]
learned_step, true_step = g["learned_step"], environment.true_step
chosen = np.flatnonzero(e_behind & (e_true >= 20) & (e_true < 70))
s, goal = e_states[chosen], e_goals[chosen]
truth = e_true[chosen]


def target(encoder, step):
    def one(state, aim):
        actions = candidates(state, aim, scale, 64, environment.moves_observation, 1)
        after = jax.vmap(lambda action: step(state, action))(actions)
        return 1.0 + jnp.min(jax.vmap(lambda point: asked.pair(encoder, point, aim))(after))
    return jax.jit(lambda: jax.lax.map(lambda pair: one(*pair), (s, goal), batch_size=64))()


def report(name, encoder):
    d = np.asarray(jax.jit(lambda: jax.lax.map(lambda pair: asked.pair(encoder, *pair), (s, goal), batch_size=256))())
    model, true = np.asarray(target(encoder, learned_step)), np.asarray(target(encoder, true_step))
    print(f"{name:42s} n {len(d)}: median d/true {np.median(d / truth):.3f}; target - d with model: median "
          f"{np.median(model - d):+.3f}, mean {np.mean(model - d):+.3f}; with true step: median {np.median(true - d):+.3f}, "
          f"mean {np.mean(true - d):+.3f}; share with true-step target > d + 0.5: {np.mean(true - d > 0.5):.3f}",
          flush=True)


print("\nBellman residual on held-out wall pairs, 20-70 true steps:", flush=True)
report("stored (run)", g["stored_encoder"])
for name, encoder in g["encoders"].items():
    report(name, encoder)
