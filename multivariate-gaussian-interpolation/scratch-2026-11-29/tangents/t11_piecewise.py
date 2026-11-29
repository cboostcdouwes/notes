"""Card T11, offline: does a time that is right in value but constant over cells make one-step search cycle near the
goal (finding 503's cell time on layout-01)? Search over the true time, continuous, against the true time read at the
centre of the state's cell (cells of CELLS full steps), with the run's stored step model and with the true step, as
`checks.acting` scores it (`searcher`, `evaluation.make_scoring`, 50 runs), and the cycling of `checks.behaviour`.

    systemd-run --user --scope -p MemoryMax=6G -p MemorySwapMax=0 uv run python <this file> RUN
"""
import sys

import gcrl  # noqa: F401

import jax
import jax.numpy as jnp
import numpy as np

from gcrl import checks, evaluation, runs, step_model
from gcrl.actions import searcher, weighed_lengths
from gcrl.training import environment_of

RUN = sys.argv[1]
root = runs.repository(runs.working_tree())
record = next(found for found in runs.records(root) if found["id"] == runs.known(root, RUN))
config = checks.config_of(record)
environment = environment_of(record["layout"], config)
scale = environment.step_scale
model = [(jnp.asarray(w[-1]), jnp.asarray(b[-1])) for w, b in runs.networks(root, RUN, 0, "model")]
predicted = step_model.after(config, environment)
steps = {"learned step": lambda s, a: predicted(model, s, a), "true step": environment.true_step}
score = evaluation.make_scoring(config, environment, checks.SHOWN_RUNS)
true = environment.true_steps
truth = jax.jit(jax.vmap(true, (0, None)))


def at_centre(size):
    def time(state, goal):
        centre = (jnp.floor(state[:2] / size) + 0.5) * size
        return true(state.at[:2].set(centre), goal)
    return time


times = {"true, continuous": true}
for cells in (0.5, 0.25):
    times[f"true at cell centres ({cells} step)"] = at_centre(cells * float(scale))
for step_name, step in steps.items():
    for name, time in times.items():
        J, Jr, shown = jax.jit(lambda: score(searcher(time, step, scale, config.act_by_search,
                                                      toward_goal=environment.moves_observation,
                                                      lengths=weighed_lengths(config.search_lengths, environment.moves_observation))))()
        moved = checks.behaviour(np.asarray(shown["start"]), np.asarray(shown["observations"]), np.asarray(shown["goal"]),
                                 lambda path, goal: truth(jnp.asarray(path), jnp.asarray(goal)))
        print(f"{step_name:12s} {name:34s} J {float(J):.3f} J^record {float(Jr):.3f} cycling {moved['cycling']}/50 "
              f"away after arrival {moved['away after arrival']:.3f}", flush=True)
