"""Card P2-10, offline replay (from replay_push_03.py): does a double estimate, or a target without the least over
candidates, lift layout-03's far learned times?

Variants:
    a   the part's update as is
    x   double: the IQE embedding's components split in two halves, two estimates sharing the encoder; every term on
        each half, each half's consistency target the other half's time after the action it finds least; the time is
        the mean of the halves
    y   no least: the consistency target is 1 + d(s', g) at the step the run actually took (s' its next state), no
        model and no candidates
    z   double with two encoders (independent initial weights): every term on each, each one's consistency target the
        other's time after the action it finds least; the time is their mean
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
VARIANTS = sys.argv[2] if len(sys.argv) > 2 else "axy"
LOG_EVERY = 2_500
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
def batch_of(key, written):
    def one(sample_key):
        step_key, offset_key = jax.random.split(sample_key)
        age = jax.random.randint(step_key, (), 0, jnp.clip(written, 1, capacity))
        at = written - 1 - age
        ahead = 1 + jnp.floor(jnp.log1p(-jax.random.uniform(offset_key)) / jnp.log(config.discount)).astype(jnp.int32)
        later = at + jnp.minimum(ahead, age)
        return (positions[at], positions[later], (later != at).astype(jnp.float32),
                positions[(at + 1) % capacity], (later - at).astype(jnp.float32))
    states, goals, weights, following, offsets = jax.vmap(one)(jax.random.split(key, config.batch_size))
    return time_to_goal.Batch(states, jnp.zeros((config.batch_size, 2)), goals, weights,
                              (following, goals, offsets))


# ---- the time of each variant
asked = time_to_goal.distance(config, environment)
steps = jax.vmap(between)
step_of = step_model.predictor(config, environment)
HALF = config.components // 2


def embeddings(encoder, states):
    return jax.vmap(lambda state: asked.embedding(encoder, state))(states)


def halves(start, end):
    """(2,): the time of each half of the components."""
    return jnp.stack([between(start[:HALF], end[:HALF]), between(start[HALF:], end[HALF:])])


def both(start, end):
    """(2,): with two encoders, `start` and `end` are (2, components, dimensions): each encoder's time."""
    return jnp.stack([between(start[0], end[0]), between(start[1], end[1])])


def embed_both(encoders, state):
    return jnp.stack([asked.embedding(encoders[0], state), asked.embedding(encoders[1], state)])


def pair_of(double):
    if not double:
        return asked.pair
    if double == "two":
        return lambda encoders, s, g: jnp.mean(both(embed_both(encoders, s), embed_both(encoders, g)))
    return lambda encoder, s, g: jnp.mean(halves(asked.embedding(encoder, s), asked.embedding(encoder, g)))


def make_update(variant):
    import optax
    optimiser = optax.adam(config.learning_rate)
    assert not config.model_bounds and not config.bound_by_length
    measure = both if variant == "z" else halves
    each_steps = jax.vmap(measure)  # (batch, 2)
    if variant == "z":
        embeddings_of = lambda encoders, states: jax.vmap(lambda state: embed_both(encoders, state))(states)
    else:
        embeddings_of = embeddings

    def targets_double(encoder, step, positions, goal_sets, key):
        around = spread(key, positions.shape[0], config.model_consistency)
        found = []
        for goals in goal_sets:
            toward = (goals - positions)[..., :2] / environment.step_scale
            straight = toward / jnp.maximum(1.0, jnp.linalg.norm(toward, axis=-1, keepdims=True))
            actions = jnp.concatenate([around, straight[:, None]], axis=1)
            after = jax.vmap(jax.vmap(step, (None, 0)), (0, 0))(positions, actions)
            embedded = jax.vmap(lambda states: embeddings_of(encoder, states))(after)
            there = embeddings_of(encoder, goals)
            values = jax.vmap(jax.vmap(measure, (0, None)), (0, 0))(embedded, there)  # (batch, actions, 2)
            chosen = jnp.argmin(values, axis=1)
            crossed = jnp.take_along_axis(values[..., ::-1], chosen[:, None, :], axis=1)[:, 0, :]
            found.append(jax.lax.stop_gradient(jnp.minimum(1.0 + crossed, LONGEST)))
        return found

    def update(state, batch, key):
        positions, goals, weights = batch.observations, batch.goals, batch.weights
        next_positions, _, offsets = batch.more
        valid = weights > 0
        key, consistency_key = jax.random.split(key)
        other_sample = jax.random.permutation(key, positions.shape[0])
        counted = jnp.maximum(jnp.sum(valid), 1)
        if variant in ("x", "z"):
            targets = targets_double(state.encoder, step_of(learned["step_model"]), positions,
                                     [goals, goals[other_sample]], consistency_key)
        else:  # y: the step actually taken
            after0 = embeddings(state.encoder, next_positions)
            there0 = embeddings(state.encoder, goals)
            targets = [jax.lax.stop_gradient(jnp.minimum(1.0 + steps(after0, there), LONGEST))
                       for there in (there0, there0[other_sample])]

        def loss(encoder):
            here, after, there = (embeddings_of(encoder, states) for states in (positions, next_positions, goals))
            if variant in ("x", "z"):
                near, far, one = each_steps(here, there), each_steps(here, there[other_sample]), each_steps(here, after)
                above = jnp.mean(jax.nn.relu(one - 1.0) ** 2 + jax.nn.relu(near - offsets[:, None]) ** 2, axis=1)
                pushed = jnp.mean(jnp.minimum(near, LONGEST) + jnp.minimum(far, LONGEST), axis=1)
                errors = jnp.mean(sum(counted_targets(t, environment.moves_observation) * (d - t) ** 2
                                      for d, t in zip((near, far), targets)), axis=1)
            else:
                near, far = steps(here, there), steps(here, there[other_sample])
                above = jax.nn.relu(steps(here, after) - 1.0) ** 2 + jax.nn.relu(near - offsets) ** 2
                pushed = jnp.minimum(near, LONGEST) + jnp.minimum(far, LONGEST)
                errors = sum(counted_targets(t, environment.moves_observation) * (d - t) ** 2
                             for d, t in zip((near, far), targets))
            total = jnp.sum(valid * (state.bound_weight * above - config.push_up * pushed)) / counted
            total = total + config.consistency_weight * jnp.sum(valid * errors) / counted
            return total, jnp.sum(valid * above) / counted

        gradient, excess = jax.grad(loss, has_aux=True)(state.encoder)
        updates, opt_state = optimiser.update(gradient, state.opt_state)
        bound_weight = jnp.maximum(state.bound_weight + config.bound_rate * (excess - config.bound_tolerance ** 2), 0.0)
        return TimeToGoal(optax.apply_updates(state.encoder, updates), opt_state, bound_weight)

    return update


def part_update(push_up):
    part = time_to_goal.make(dataclasses.replace(config, push_up=push_up), environment)
    return part.init, lambda state, batch, key: part.update(state, None, batch, key, jnp.asarray(True), learned)[0]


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


def scorers(double):
    pair = pair_of(double)
    on_pairs = jax.jit(lambda encoder: jax.lax.map(lambda one: pair(encoder, *one), (e_states, e_goals), batch_size=256))
    time_of = lambda encoder: (lambda state, goal: pair(encoder, state, goal))
    ratios = lambda encoder: [float(np.median((np.asarray(on_pairs(encoder)) / e_true_np)[
        (e_true_np >= lo) & (e_true_np < hi)])) for lo, hi in BINS]
    true_j = jax.jit(lambda encoder: score(searcher(time_of(encoder), environment.true_step, scale, toward_goal=aim)))
    model_j = jax.jit(lambda encoder: score(searcher(time_of(encoder), learned_step, scale, toward_goal=aim)))
    return ratios, true_j, model_j


def train(name, init, update, double):
    ratios, true_j, model_j = scorers(double)
    state = init(jax.random.PRNGKey(0))

    def one(state, g):
        key = jax.random.fold_in(jax.random.PRNGKey(7), g)
        written = jnp.minimum(written_total, 250 + 5 * g + 1)
        batch = batch_of(jax.random.fold_in(key, 0), written)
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


init_a, update_a = part_update(config.push_up)
def init_two(key):
    first, second = init_a(key), init_a(jax.random.fold_in(key, 99))
    import optax
    encoders = (first.encoder, second.encoder)
    return TimeToGoal(encoders, optax.adam(config.learning_rate).init(encoders), first.bound_weight)


variants = {"a": ("a  as is", init_a, update_a, False), "x": ("x  double (halves)", init_a, make_update("x"), True),
            "z": ("z  double (two encoders)", init_two, make_update("z"), "two"),
            "y": ("y  no least: the step taken", init_a, make_update("y"), False)}
results = {}
for letter in VARIANTS:
    name, init, update, double = variants[letter]
    results[name] = train(name, init, update, double)
print("\nsummary (final):", flush=True)
for name, (r, t, m) in results.items():
    print(f"  {name:32s} ratios {fmt_r(r)} | true step {fmt_j(t)} | stored model {fmt_j(m)}", flush=True)
