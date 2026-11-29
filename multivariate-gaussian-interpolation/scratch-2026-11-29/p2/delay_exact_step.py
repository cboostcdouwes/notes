"""Delay of 2 with own actions 2: rescore a run's networks with the exact step of the delayed world (the queue is the
own actions), to tell whether the step model or the time limits reaching."""
import sys
import jax.numpy as jnp
import gcrl
from gcrl import training, checks, runs
from gcrl.environment import world

run = sys.argv[1]
original = training.environment_of


def patched(layout, config):
    environment = original(layout, config)
    plain = world(layout, config.step_length, 0)
    k = config.own_actions

    def step(observation, action):
        given = observation[-2 * k:].reshape(k, 2)
        position = plain.true_step(observation[:-2 * k], given[0])
        return jnp.concatenate([position, given[1:].reshape(-1), action.astype(observation.dtype)])

    return environment._replace(true_step=step)


training.environment_of = patched
found = checks.rescore(runs.repository(runs.working_tree()), run, {"exact_step": {"exact_step": True}})
for step, rows in found.items():
    for name, members in rows.items():
        print(step, name, [(round(m["J"], 3), round(m["J^record"], 3)) for m in members])
