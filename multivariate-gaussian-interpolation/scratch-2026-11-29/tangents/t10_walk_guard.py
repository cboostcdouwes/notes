"""Card T10, offline replay (from partner 2's replay_near_03.py): does a walk guard on the step model in the
time-to-goal's consistency targets lift layout-03's far times as a leak-free step does (finding 214)?

The guard: the stored (leaky) step model's landing counts only if walking confirms the move: the landing's cell is the
state's own, or the walked shortest path between the two cells (`graph.cells` of the run's whole recorded experience,
cells of half a step, weighed by the stored time-to-goal) is at most `graph.CONFIRMED` full steps longer than the
learned time between their centres; otherwise the action is taken to stay where it is (its target 1 + d(s, g)).
The cells come from all 12,000 recorded steps, also those the replay's growing store has not reached yet: an upper
bound on what the agent's own cells would give.
Variants added: W / w   the stored model with the walk guard (all targets counting as in a / b: W as is); M   D (the
measured-Fourier model) with the walk guard.

Partner 2's card P2-12, offline replay (from replay_push_03.py): do the consistency targets under 2 that never count keep
layout-03's far learned times short?

Variants, each with the run's stored step model in the targets and with the true step (capital letter):
    a / A   the part's update as is (targets under 2 do not count where a step can land on the goal)
    b / B   every target counts (`counted_targets` all true)
    c / C   `consistency_near`: the straight action costs its length, every target counts
    E / G / L   D with the time-to-goal's learning rate 2 / 4 / 8 times; H  D with its batch 2 times (does the far band climb
            in fewer gradient steps)
    I / J   D with the consistency on a third of the batch / with 2 actions on half of it (cheaper, to take gradient
            steps every 3 advances within the budget: set EVERY=3); K  I with the learning rate 4 times
    D       as is, with the step model of MODEL_RUN (partner 3's measured-Fourier layout-03 run) held fixed in the
            targets; needs that run's code (`model_fourier_measured`, work/stage1-rows)
Below: the original card's notes, for the machinery.

Card I5, offline replay: does a push aimed at pairs behind a wall lift layout-03's far learned times?

Replays the time-to-goal's own training update (`time_to_goal.make(config, environment).update`: push-up, data bounds,
model consistency through the run's stored step model, its last evaluation's) on batches drawn from run
20261128-222123-probe-03's recorded experience as the ring store draws them (`experience.ring`: a uniformly held step
of those written, a goal a geometric number of steps ahead within what was written). The store grows as in the run:
gradient step g draws from the first 250 + 5 g + 1 steps (learn_start 250, gradient_every 5), all 12,000 from
gradient step 2,350 on (the run's own count). Fresh encoder of the run's shapes, same initial weights, data and keys
for every variant.

Variants:
    a   the part's update as is
    b   the part's update with push_up times 10
    c   (a) + an oracle push: -1 * min(d, LONGEST) on the push pairs (state, another sample's goal) that are behind a
        wall by the true time: true time >= 2 * straight line and >= 5 steps
    d   (a) + a hard push: -1 * min(d, LONGEST) on, per valid state, the 4 batch goals of other valid samples with the
        least learned time (chosen by the encoder before the update, no gradient through the choice)
    e   (c) with the oracle push's weight 10
    f   (a) + the model-consistency term (its target, 1 + least d(m(s, a), g) over its actions, no gradient through
        it, `consistency_weight`, `counted_targets`) on, per valid state, the k = 4 batch goals of other valid samples
        with the least learned time; summed over the k pairs and divided by the valid samples, as the part's own
        near and far terms are
    g   (f) with k = 16
    h   (g) with the true step in place of the stored step model in the hard pairs' targets only
The extra terms are summed over pairs and divided by the valid samples, as the part's own push. (c) and (d) run a
copy of the part's update with the extra term in its loss (`update_with`); with no extra term the copy is checked to
give the part's own update to float precision.

Scores: learned/true median at 10-20, 20-40, 40-70 true steps on fixed uniform pairs of free states; J and J^record of
`searcher` over the learned time with the true step and with the stored step model, as `checks.acting` scores it
(`evaluation.make_scoring`), with 100 evaluation runs.

    systemd-run --user --scope -p MemoryMax=6G -p MemorySwapMax=0 uv run python <this file> [STEPS] [VARIANTS]
"""
import dataclasses
import sys
import time as clock

import gcrl  # noqa: F401  before JAX

import jax
import jax.numpy as jnp
import numpy as np

from gcrl import checks, evaluation, graph, networks, runs, step_model, time_to_goal
from gcrl.actions import searcher
from gcrl.environment import world
from gcrl.time_to_goal import LONGEST, TimeToGoal, between, counted_targets, spread

RUN = "20261128-222123-probe-03"
STEPS = int(sys.argv[1]) if len(sys.argv) > 1 else 10_000
VARIANTS = sys.argv[2] if len(sys.argv) > 2 else "aAbBcC"
EVERY = int(__import__('os').environ.get('EVERY', 5))  # advances per gradient step: how fast the store grows
LOG_EVERY = int(__import__('os').environ.get('LOG_EVERY', 2_500))
PAIRS = 8000
BINS = ((10, 20), (20, 40), (40, 70))
K = 4

root = runs.repository(runs.working_tree())
record = next(found for found in runs.records(root) if found["id"] == runs.known(root, RUN))
config = dataclasses.replace(checks.config_of(record), eval_runs=100)
environment = world(record["layout"], config.step_length, 0)
scale = environment.step_scale
true_steps = environment.true_steps
recorded = runs.experience(root, RUN)
assert not recorded["reset"].any(), "drawn as one rollout without resets"
positions = jnp.asarray(recorded["position"][0, :, 0])
written_total = positions.shape[0]
capacity = min(config.buffer_steps, config.steps)
assert written_total == capacity == config.steps, (written_total, capacity)
print(f"run {RUN}: {written_total} recorded steps; batch {config.batch_size}, push_up {config.push_up}, "
      f"model_consistency {config.model_consistency}, consistency_weight {config.consistency_weight}, bound_rate "
      f"{config.bound_rate}, bound_by_length {config.bound_by_length}, model_bounds {config.model_bounds}; "
      f"{STEPS} gradient steps, variants {VARIANTS}", flush=True)

last = lambda name: [(jnp.asarray(weight[-1]), jnp.asarray(bias[-1])) for weight, bias in
                     runs.networks(root, RUN, 0, name)]
stored_encoder, stored_model = last("time_to_goal"), last("model")
learned = {"step_model": step_model.StepModel(stored_model, None)}


# ---- batches as the ring draws them, from the first `written` recorded steps
def batch_of(key, written, size=None):
    size = size or config.batch_size
    def one(sample_key):
        step_key, offset_key = jax.random.split(sample_key)
        age = jax.random.randint(step_key, (), 0, jnp.clip(written, 1, capacity))
        at = written - 1 - age
        ahead = 1 + jnp.floor(jnp.log1p(-jax.random.uniform(offset_key)) / jnp.log(config.discount)).astype(jnp.int32)
        later = at + jnp.minimum(ahead, age)
        return (positions[at], positions[later], (later != at).astype(jnp.float32),
                positions[(at + 1) % capacity], (later - at).astype(jnp.float32))
    states, goals, weights, following, offsets = jax.vmap(one)(jax.random.split(key, size))
    return time_to_goal.Batch(states, jnp.zeros((size, 2)), goals, weights,
                              (following, goals, offsets))


# ---- the variants: the part's own update with settings changed
asked = time_to_goal.distance(config, environment)


MODEL_RUN = "20261129-014711-mset-03"


def part_update(model_run=None, **changes):
    used, held = config, learned
    if model_run is not None:
        other = next(found for found in runs.records(root) if found["id"] == runs.known(root, model_run))
        other_config = checks.config_of(other)
        model_fields = {name: getattr(other_config, name) for name in ("model_fourier", "model_fourier_scale",
                                                                       "model_fourier_measured", "hidden")}
        used = dataclasses.replace(config, **model_fields)
        model = [(jnp.asarray(weight[-1]), jnp.asarray(bias[-1])) for weight, bias in runs.networks(root, model_run, 0,
                                                                                                    "model")]
        held = {"step_model": step_model.StepModel(model, None)}
        print(f"  step model of {model_run}: {model_fields}", flush=True)
    part = time_to_goal.make(dataclasses.replace(used, **changes), environment)
    return part.init, lambda state, batch, key: part.update(state, None, batch, key, jnp.asarray(True), held)[0]


# ---- fixed uniform pairs of free states, and the scores
held_key = jax.random.PRNGKey(12345)
first, second = jax.random.split(held_key)
draw = jax.vmap(environment.draw_goal)
e_states, e_goals = draw(jax.random.split(first, PAIRS)), draw(jax.random.split(second, PAIRS))
e_true_np = np.asarray(jax.jit(lambda s, g: jax.lax.map(lambda one: true_steps(*one), (s, g), batch_size=256))(
    e_states, e_goals))
score = evaluation.make_scoring(config, environment)
aim = environment.moves_observation
predicted = step_model.after(config, environment)
learned_step = lambda state, action: predicted(stored_model, state, action)
fmt_r = lambda r: "  ".join(f"{lo}-{hi} {value:.3f}" for (lo, hi), value in zip(BINS, r))
fmt_j = lambda found: f"J {float(found[0]):.4f} J^rec {float(found[1]):.4f}"
on_pairs = jax.jit(lambda encoder: jax.lax.map(lambda one: asked.pair(encoder, *one), (e_states, e_goals),
                                               batch_size=256))
time_of = lambda encoder: (lambda state, goal: asked.pair(encoder, state, goal))
ratios = lambda encoder: [float(np.median((np.asarray(on_pairs(encoder)) / e_true_np)[
    (e_true_np >= lo) & (e_true_np < hi)])) for lo, hi in BINS]
true_j = jax.jit(lambda encoder: score(searcher(time_of(encoder), environment.true_step, scale, toward_goal=aim)))
model_j = jax.jit(lambda encoder: score(searcher(time_of(encoder), learned_step, scale, toward_goal=aim)))


def train(name, init, update, size=None):
    state = init(jax.random.PRNGKey(0))

    def one(state, g):
        key = jax.random.fold_in(jax.random.PRNGKey(7), g)
        written = jnp.minimum(written_total, 250 + EVERY * g + 1)
        batch = batch_of(jax.random.fold_in(key, 0), written, size)
        return update(state, batch, jax.random.fold_in(key, 1)), None

    @jax.jit
    def stretch(state, start):
        return jax.lax.scan(one, state, start + jnp.arange(LOG_EVERY))[0]

    print(f"\nvariant {name}:", flush=True)
    for start in range(0, STEPS, LOG_EVERY):
        state = jax.block_until_ready(stretch(state, start))
        print(f"  step {start + LOG_EVERY:6d}  ratios {fmt_r(ratios(state.encoder))} | true step "
              f"{fmt_j(true_j(state.encoder))}", flush=True)
    final = ratios(state.encoder), true_j(state.encoder), model_j(state.encoder)
    print(f"  final: ratios {fmt_r(final[0])} | true step {fmt_j(final[1])} | stored model {fmt_j(final[2])}", flush=True)
    return final


original_counted = time_to_goal.counted_targets
variants = {"a": ("a  as is", {}, False), "A": ("A  as is, true step", {"exact_step": True}, False),
            "b": ("b  every target counts", {}, True), "B": ("B  every target counts, true step", {"exact_step": True}, True),
            "c": ("c  consistency_near", {"consistency_near": True}, False),
            "C": ("C  consistency_near, true step", {"consistency_near": True, "exact_step": True}, False),
            "D": ("D  as is, measured-Fourier step model", {"model_run": MODEL_RUN}, False),
            "E": ("E  D, learning rate x2", {"model_run": MODEL_RUN, "learning_rate": 2 * config.learning_rate}, False),
            "G": ("G  D, learning rate x4", {"model_run": MODEL_RUN, "learning_rate": 4 * config.learning_rate}, False),
            "H": ("H  D, batch x2", {"model_run": MODEL_RUN, "batch": 2 * config.batch_size}, False),
            "L": ("L  D, learning rate x8", {"model_run": MODEL_RUN, "learning_rate": 8 * config.learning_rate}, False),
            "I": ("I  D, consistency on a third of the batch", {"model_run": MODEL_RUN, "consistency_part": 3}, False),
            "J": ("J  D, consistency with 2 actions on half the batch",
                  {"model_run": MODEL_RUN, "model_consistency": 2, "consistency_part": 2}, False),
            "K": ("K  I with learning rate x4", {"model_run": MODEL_RUN, "consistency_part": 3,
                                                 "learning_rate": 4 * config.learning_rate}, False)}
# ---- the walk guard (card T10)
from gcrl import graph as graph_module
guard_embed = lambda observation: asked.embedding(stored_encoder, observation)
stored_scale = float(np.asarray(runs.networks(root, RUN, 0, "graph")[1][0][-1]).reshape(-1)[0])
cells = graph_module.cells(guard_embed, between, np.asarray(positions), np.asarray(recorded["reset"][0, :, 0]),
                           0.5 * float(scale), 2, graph_module.CONFIRMED * stored_scale)
print(f"walk guard: {int((np.asarray(cells.keys) != graph_module.CELL_SENTINEL).sum())} cells, learned full step "
      f"{stored_scale:.3f}", flush=True)
size_cell = 0.5 * float(scale)


def guarded(step):
    def guarded_step(observation, action):
        landing = step(observation, action)
        def cell_of(point):
            key = graph_module.cell_keys(point, size_cell, 2)
            index = jnp.clip(jnp.searchsorted(cells.keys, key), 0, cells.keys.shape[0] - 1)
            return index, cells.keys[index] == key
        here, here_known = cell_of(observation)
        there, there_known = cell_of(landing)
        learned_apart = between(guard_embed(cells.centres[here]), guard_embed(cells.centres[there]))
        confirmed = (here == there) | (here_known & there_known
                                       & (cells.paths[here, there] <= learned_apart + graph_module.CONFIRMED * stored_scale))
        return jnp.where(confirmed, landing, observation)
    return guarded_step


original_predictor = step_model.predictor
guarded_predictor = lambda config, environment: (lambda state: guarded(original_predictor(config, environment)(state)))
variants["W"] = ("W  as is, walk-guarded stored model", {}, False)
variants["w"] = ("w  every target counts, walk-guarded", {}, True)
variants["M"] = ("M  D (measured-Fourier) walk-guarded", {"model_run": MODEL_RUN}, False)

results = {}
for letter in VARIANTS:
    step_model.predictor = guarded_predictor if letter in "WwM" else original_predictor
    name, changes, every = variants[letter]
    changes = dict(changes)
    size = changes.pop("batch", None)
    time_to_goal.counted_targets = (lambda target, moves: jnp.ones_like(target, dtype=bool)) if every else original_counted
    results[name] = train(name, *part_update(**changes), size=size)
time_to_goal.counted_targets = original_counted
step_model.predictor = original_predictor
print("\nsummary (final):", flush=True)
for name, (r, t, m) in results.items():
    print(f"  {name:36s} ratios {fmt_r(r)} | true step {fmt_j(t)} | stored model {fmt_j(m)}", flush=True)
