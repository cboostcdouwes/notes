"""No-hints run: rescore its networks with one hint given back to the acting side (step_scale, moves_observation or
the bounds), to see which withheld hint costs its J."""
import sys
import jax.numpy as jnp
import gcrl
from gcrl import training, checks, runs
from gcrl.environment import world

run, hint = sys.argv[1], sys.argv[2]
original = training.environment_of


def patched(layout, config):
    environment = original(layout, config)
    plain = world(layout, config.step_length, 0)
    given = {"step_scale": dict(step_scale=plain.step_scale), "moves_observation": dict(moves_observation=True),
             "bounds": dict(observation_low=plain.observation_low, observation_high=plain.observation_high)}[hint]
    return environment._replace(**given)


training.environment_of = patched
found = checks.rescore(runs.repository(runs.working_tree()), run, {})
for step, rows in found.items():
    for name, members in rows.items():
        print(hint, step, name, [(round(m["J"], 3), round(m["J^record"], 3)) for m in members])
