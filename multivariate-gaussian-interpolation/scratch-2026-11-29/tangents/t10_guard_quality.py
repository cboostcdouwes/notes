"""Card T10, offline: how well the walk guard tells the step model's leaks from its right moves. On 20,000 fresh free
states and actions of layout-03, the stored step model's landing against the true one: a leak is a landing more than
0.25 of a step from the truth and farther along the aim than the truth; the guard refuses a landing whose cell is
not the state's own and whose walked path from the state's cell is more than `graph.CONFIRMED` full steps over the
learned time between the cells' centres (cells of the run's whole experience). Reports the share of leaks refused and
of right moves refused, for the stored model and the measured-Fourier model of MODEL_RUN.

    systemd-run --user --scope -p MemoryMax=6G -p MemorySwapMax=0 uv run python <this file>
"""
import dataclasses

import gcrl  # noqa: F401

import jax
import jax.numpy as jnp
import numpy as np

from gcrl import checks, graph, runs, step_model, time_to_goal
from gcrl.environment import world

RUN, MODEL_RUN = "20261128-222123-probe-03", "20261129-014711-mset-03"
root = runs.repository(runs.working_tree())
record = next(found for found in runs.records(root) if found["id"] == runs.known(root, RUN))
config = checks.config_of(record)
environment = world(record["layout"], config.step_length, 0)
scale = float(environment.step_scale)
recorded = runs.experience(root, RUN)
positions = np.asarray(recorded["position"][0, :, 0])
last = lambda run, name: [(jnp.asarray(w[-1]), jnp.asarray(b[-1])) for w, b in runs.networks(root, run, 0, name)]
encoder = last(RUN, "time_to_goal")
asked = time_to_goal.distance(config, environment)
embed = lambda observation: asked.embedding(encoder, observation)
learned_step = float(np.asarray(runs.networks(root, RUN, 0, "graph")[1][0][-1]).reshape(-1)[0])
cells = graph.cells(embed, time_to_goal.between, positions, np.asarray(recorded["reset"][0, :, 0]), 0.5 * scale, 2,
                    graph.CONFIRMED * learned_step)


SHIFTS = graph._shifts(2)


def refused_near(observation, landing, slack):
    """Refused only when no walked cell next to the landing's (or its own) is reached from the state's cell by
    walking within `slack` full steps over the learned time."""
    def cell_of(key):
        index = jnp.clip(jnp.searchsorted(cells.keys, key), 0, cells.keys.shape[0] - 1)
        return index, cells.keys[index] == key
    here, here_known = cell_of(graph.cell_keys(observation, 0.5 * scale, 2))
    around, known = jax.vmap(cell_of)(graph.cell_keys(landing, 0.5 * scale, 2) + SHIFTS)
    own = embed(cells.centres[here])
    apart = jax.vmap(lambda c: time_to_goal.between(own, embed(c)))(cells.centres[around])
    reached = known & (cells.paths[here, around] <= apart + slack * learned_step)
    return here_known & ~jnp.any(reached | (around == here))


def refused(observation, landing):
    def cell_of(point):
        key = graph.cell_keys(point, 0.5 * scale, 2)
        index = jnp.clip(jnp.searchsorted(cells.keys, key), 0, cells.keys.shape[0] - 1)
        return index, cells.keys[index] == key
    here, here_known = cell_of(observation)
    there, there_known = cell_of(landing)
    apart = time_to_goal.between(embed(cells.centres[here]), embed(cells.centres[there]))
    confirmed = (here == there) | (here_known & there_known
                                   & (cells.paths[here, there] <= apart + graph.CONFIRMED * learned_step))
    return ~confirmed


key = jax.random.PRNGKey(3)
states = jax.vmap(environment.draw_goal)(jax.random.split(key, 20000))
angles = jax.random.uniform(jax.random.fold_in(key, 1), (20000,), maxval=2 * jnp.pi)
actions = jnp.stack([jnp.cos(angles), jnp.sin(angles)], -1)
truth = np.asarray(jax.jit(jax.vmap(environment.true_step))(states, actions))
other = next(found for found in runs.records(root) if found["id"] == runs.known(root, MODEL_RUN))
other_config = checks.config_of(other)
models = {"stored (probe-03)": (config, last(RUN, "model")),
          "measured-Fourier (mset-03)": (dataclasses.replace(config, **{name: getattr(other_config, name) for name in (
              "model_fourier", "model_fourier_scale", "model_fourier_measured", "hidden")}), last(MODEL_RUN, "model"))}
for name, (used, model) in models.items():
    predicted = step_model.after(used, environment)
    guess = np.asarray(jax.jit(jax.vmap(lambda s, a: predicted(model, s, a)))(states, actions))
    error = np.linalg.norm(guess - truth, axis=-1) / scale
    along = np.sum((guess - truth) * np.asarray(actions), -1) / scale
    leak = (error > 0.25) & (along > 0)
    flag = np.asarray(jax.jit(jax.vmap(refused))(states, jnp.asarray(guess)))
    for slack in (1.0, 2.0):
        near_flag = np.asarray(jax.jit(jax.vmap(lambda s, l: refused_near(s, l, slack)))(states, jnp.asarray(guess)))
        print(f"  near-cells guard, slack {slack:g}: refuses {near_flag[leak].mean():.2%} of leaks and "
              f"{near_flag[~leak].mean():.2%} of the rest ({near_flag[error < 0.1].mean():.2%} of moves within 0.1 step)",
              flush=True)
    print(f"{name}: leaks {leak.mean():.3f} of moves; guard refuses {flag[leak].mean():.2%} of leaks and "
          f"{flag[~leak].mean():.2%} of the rest ({flag[error < 0.1].mean():.2%} of moves within 0.1 step of the truth)",
          flush=True)
