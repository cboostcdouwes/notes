"""Curved card: on a layout under `embedded-curved` (and `embedded` for comparison), the observation distance a full
step moves, in units of the environment's step_scale: what every raw-distance nearness rule (early tries'
EARLY_REACH, graph.travel's "moved at least half a step", passages) takes as one step. Random full steps from
random free starts. usage: curved_steps.py LAYOUT"""
import sys

import jax
import jax.numpy as jnp
import numpy as np

from gcrl.config import Config
from gcrl.training import environment_of

layout = sys.argv[1] if sys.argv[1].startswith("layout-") or not sys.argv[1].isdigit() else f"layout-{int(sys.argv[1]):02d}"
for variant in ("", "embedded", "embedded-curved"):
    config = Config(variant=variant) if variant else Config()
    env = environment_of(layout, config)
    keys = jax.random.split(jax.random.PRNGKey(0), 4000)

    def one(key):
        reset_key, action_key, step_key = jax.random.split(key, 3)
        observation, state = env.reset(reset_key)
        angle = jax.random.uniform(action_key, maxval=2 * jnp.pi)
        observed, _, _ = env.step(step_key, state, jnp.array([jnp.cos(angle), jnp.sin(angle)]))
        return jnp.linalg.norm(observed - observation)

    lengths = np.asarray(jax.vmap(one)(keys)) / float(env.step_scale)
    moved = lengths[lengths > 1e-6]
    print(f"{variant or 'plain':16s} steps moved {len(moved)}/{len(lengths)}; length/step_scale "
          f"p5 {np.percentile(moved, 5):.2f} p25 {np.percentile(moved, 25):.2f} p50 {np.median(moved):.2f} "
          f"p75 {np.percentile(moved, 75):.2f} p95 {np.percentile(moved, 95):.2f}; under 0.5: {(moved < 0.5).mean():.2f}")
