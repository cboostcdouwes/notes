"""Card I5, offline replay: does a push aimed at pairs behind a wall lift layout-03's far learned times?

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
VARIANTS = sys.argv[2] if len(sys.argv) > 2 else "abcde"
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


# ---- a copy of `time_to_goal.make`'s update with an extra term in its loss
asked = time_to_goal.distance(config, environment)
steps = jax.vmap(between)
step_of = step_model.predictor(config, environment)
all_pairs = jax.vmap(jax.vmap(between, (None, 0)), (0, None))


def embeddings(encoder, states):
    return jax.vmap(lambda state: asked.embedding(encoder, state))(states)


def consistency_targets(encoder, step, positions, goal_sets, key):
    around = spread(key, positions.shape[0], config.model_consistency)
    targets = []
    for goals in goal_sets:
        actions = around
        if environment.moves_observation:
            toward = (goals - positions)[..., :environment.action_dimensions] / environment.step_scale
            straight = toward / jnp.maximum(1.0, jnp.linalg.norm(toward, axis=-1, keepdims=True))
            actions = jnp.concatenate([around, straight[:, None]], axis=1)
        after = jax.vmap(jax.vmap(step, (None, 0)), (0, 0))(positions, actions)
        embedded = jax.vmap(lambda states: embeddings(encoder, states))(after)
        there = embeddings(encoder, goals)
        remaining = jax.vmap(jax.vmap(between, (0, None)), (0, 0))(embedded, there)
        targets.append(jax.lax.stop_gradient(jnp.minimum(1.0 + jnp.min(remaining, axis=1), LONGEST)))
    return targets


def make_update(push_up, extra, oracle_weight=1.0, k=K, hard_step=None):
    """extra in (None, "oracle", "hard", "hard consistency")."""
    import optax
    optimiser = optax.adam(config.learning_rate)
    assert not config.model_bounds and not config.bound_by_length

    def update(state, batch, key):
        positions, goals, weights = batch.observations, batch.goals, batch.weights
        next_positions, _, offsets = batch.more
        valid = weights > 0
        key, consistency_key = jax.random.split(key)
        other_sample = jax.random.permutation(key, positions.shape[0])
        counted = jnp.maximum(jnp.sum(valid), 1)
        targets = consistency_targets(state.encoder, step_of(learned["step_model"]), positions,
                                      [goals, goals[other_sample]], consistency_key)
        if extra == "oracle":
            pushed_goals = goals[other_sample]
            true = jax.vmap(true_steps)(positions, pushed_goals)
            line = jnp.linalg.norm(positions - pushed_goals, axis=-1) / scale
            behind = ((true >= 5.0) & (true >= 2.0 * line)).astype(jnp.float32)
        if extra in ("hard", "hard consistency"):
            here0, there0 = embeddings(state.encoder, positions), embeddings(state.encoder, goals)
            d = jax.lax.map(lambda row: all_pairs(row[None], there0)[0], here0, batch_size=16)
            n = positions.shape[0]
            excluded = jnp.eye(n, dtype=bool) | ~valid[None, :]
            _, hardest = jax.lax.top_k(-jnp.where(excluded, jnp.inf, d), k)  # (n, k)
            hardest = jax.lax.stop_gradient(hardest)
        if extra == "hard consistency":
            # one of the k goal sets at a time, to bound the memory
            hard_targets = jax.lax.map(
                lambda j: consistency_targets(state.encoder, hard_step or step_of(learned["step_model"]), positions,
                                              [goals[hardest[:, j]]], jax.random.fold_in(consistency_key, 1 + j))[0],
                jnp.arange(k)).T  # (n, k)

        def loss(encoder):
            here, after, there = (embeddings(encoder, states) for states in (positions, next_positions, goals))
            near, far = steps(here, there), steps(here, there[other_sample])
            above_bounds = jax.nn.relu(steps(here, after) - 1.0) ** 2 + jax.nn.relu(near - offsets) ** 2
            pushed_up = jnp.minimum(near, LONGEST) + jnp.minimum(far, LONGEST)
            advantages = near - 1.0 - steps(after, there)
            total = jnp.sum(valid * (state.bound_weight * above_bounds - push_up * pushed_up)) / counted
            errors = sum(counted_targets(target, environment.moves_observation) * (dd - target) ** 2
                         for dd, target in zip((near, far), targets))
            total = total + config.consistency_weight * jnp.sum(valid * errors) / counted
            if extra == "oracle":
                total = total - oracle_weight * jnp.sum(valid * behind * jnp.minimum(far, LONGEST)) / counted
            if extra == "hard":
                hard = jax.vmap(lambda h, idx: steps(jnp.repeat(h[None], k, 0), there[idx]))(here, hardest)
                total = total - jnp.sum(valid[:, None] * jnp.minimum(hard, LONGEST)) / counted
            if extra == "hard consistency":
                hard = jax.vmap(lambda h, idx: steps(jnp.repeat(h[None], k, 0), there[idx]))(here, hardest)
                hard_errors = counted_targets(hard_targets, environment.moves_observation) * (hard - hard_targets) ** 2
                total = total + config.consistency_weight * jnp.sum(valid[:, None] * hard_errors) / counted
            return total, (advantages, jnp.sum(valid * above_bounds) / counted)

        gradient, (advantages, excess) = jax.grad(loss, has_aux=True)(state.encoder)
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
e_true = jax.jit(lambda s, g: jax.lax.map(lambda one: true_steps(*one), (s, g), batch_size=256))(e_states, e_goals)
e_true_np = np.asarray(e_true)
print("held-out pairs per bin: " + ", ".join(f"{lo}-{hi}: {int(np.sum((e_true_np >= lo) & (e_true_np < hi)))}"
                                             for lo, hi in BINS), flush=True)


@jax.jit
def learned_on_pairs(encoder):
    return jax.lax.map(lambda one: asked.pair(encoder, *one), (e_states, e_goals), batch_size=256)


def ratios(encoder):
    ratio = np.asarray(learned_on_pairs(encoder)) / e_true_np
    return [float(np.median(ratio[(e_true_np >= lo) & (e_true_np < hi)])) for lo, hi in BINS]


e_line = np.linalg.norm(np.asarray(e_states) - np.asarray(e_goals), axis=-1) / float(scale)
e_behind = (e_true_np >= 5) & (e_true_np >= 2 * e_line)
e_sight = e_true_np <= 1.01 * e_line


def shape(encoder):
    """Per bin 20-40 and 40-70: correlation of the learned time with the true time and with the straight line, and
    the median learned/true of pairs behind a wall and of pairs in sight."""
    learned_np = np.asarray(learned_on_pairs(encoder))
    ratio = learned_np / e_true_np
    out = []
    for lo, hi in BINS[1:]:
        inside = (e_true_np >= lo) & (e_true_np < hi)
        corr = lambda other: np.corrcoef(learned_np[inside], other[inside])[0, 1]
        wall, sight = inside & e_behind, inside & e_sight
        out.append(f"{lo}-{hi}: corr true {corr(e_true_np):+.2f} line {corr(e_line):+.2f}, ratio wall "
                   f"{np.median(ratio[wall]) if wall.any() else float('nan'):.3f} (n {wall.sum()}) sight "
                   f"{np.median(ratio[sight]) if sight.any() else float('nan'):.3f} (n {sight.sum()})")
    return " | ".join(out)


score = evaluation.make_scoring(config, environment)
aim = environment.moves_observation
predicted = step_model.after(config, environment)
learned_step = lambda state, action: predicted(stored_model, state, action)
time_of = lambda encoder: (lambda state, goal: asked.pair(encoder, state, goal))
score_true = jax.jit(lambda encoder: score(searcher(time_of(encoder), environment.true_step, scale, toward_goal=aim)))
score_model = jax.jit(lambda encoder: score(searcher(time_of(encoder), learned_step, scale, toward_goal=aim)))
fmt_r = lambda r: "  ".join(f"{lo}-{hi} {value:.3f}" for (lo, hi), value in zip(BINS, r))
fmt_j = lambda found: f"J {float(found[0]):.4f} J^rec {float(found[1]):.4f}"

t_starts, t_goals = evaluation.tasks(config, environment)
t_true = np.asarray(jax.vmap(true_steps)(jax.vmap(environment.observe)(t_starts), t_goals))
print(f"evaluation tasks' true steps: quantiles 10/50/90 {np.percentile(t_true, [10, 50, 90]).round(1)}, max "
      f"{t_true.max():.1f}", flush=True)

print(f"\nstored learned time (run's last evaluation): ratios {fmt_r(ratios(stored_encoder))} | true step "
      f"{fmt_j(score_true(stored_encoder))} | stored model {fmt_j(score_model(stored_encoder))}", flush=True)
print(f"  shape: {shape(stored_encoder)}", flush=True)


# ---- check the copy against the part's own update
def check_copy(count=30):
    init, own = part_update(config.push_up)
    copy = make_update(config.push_up, None)
    a = b = init(jax.random.PRNGKey(0))
    own, copy = jax.jit(own), jax.jit(copy)
    for g in range(count):
        key = jax.random.fold_in(jax.random.PRNGKey(7), g)
        batch = batch_of(jax.random.fold_in(key, 0), 250 + 5 * g + 1)
        a, b = own(a, batch, jax.random.fold_in(key, 1)), copy(b, batch, jax.random.fold_in(key, 1))
    diff = max(float(jnp.max(jnp.abs(x - y))) for x, y in zip(jax.tree.leaves(a.encoder), jax.tree.leaves(b.encoder)))
    print(f"copy of the update vs the part's own, {count} steps: largest weight difference {diff:.2e}", flush=True)


check_copy()


encoders = {}  # name -> final encoder, for scripts that run this one


def train(name, init, update):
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
    started = clock.time()
    for start in range(0, STEPS, LOG_EVERY):
        before = clock.time()
        state = jax.block_until_ready(stretch(state, start))
        per_step = (clock.time() - before) / LOG_EVERY * 1000
        print(f"  step {start + LOG_EVERY:6d}  ratios {fmt_r(ratios(state.encoder))} | true step "
              f"{fmt_j(score_true(state.encoder))}   ({clock.time() - started:.0f} s; {per_step:.2f} ms per "
              f"gradient step{', with compiling' if start == 0 else ''})", flush=True)
        if (start + LOG_EVERY) % 10_000 == 0 and start + LOG_EVERY < STEPS:
            print(f"  at {start + LOG_EVERY}: stored model {fmt_j(score_model(state.encoder))} | shape: "
                  f"{shape(state.encoder)}", flush=True)
    encoders[name] = state.encoder
    final = ratios(state.encoder), score_true(state.encoder), score_model(state.encoder)
    print(f"  shape: {shape(state.encoder)}", flush=True)
    print(f"  final: ratios {fmt_r(final[0])} | true step {fmt_j(final[1])} | stored model {fmt_j(final[2])}",
          flush=True)
    return final


variants = {
    "a": ("a  as is", lambda: part_update(config.push_up)),
    "b": ("b  push-up x10", lambda: part_update(10 * config.push_up)),
    "c": ("c  + oracle push behind walls", lambda: (part_update(config.push_up)[0],
                                                     make_update(config.push_up, "oracle"))),
    "d": ("d  + hard push, 4 least-time batch goals", lambda: (part_update(config.push_up)[0],
                                                                make_update(config.push_up, "hard"))),
    "e": ("e  + oracle push x10", lambda: (part_update(config.push_up)[0],
                                            make_update(config.push_up, "oracle", 10.0))),
    "f": ("f  + consistency on 4 least-time batch goals", lambda: (
        part_update(config.push_up)[0], make_update(config.push_up, "hard consistency", k=4))),
    "g": ("g  + consistency on 16 least-time batch goals", lambda: (
        part_update(config.push_up)[0], make_update(config.push_up, "hard consistency", k=16))),
    "h": ("h  (g) with the true step in its targets", lambda: (
        part_update(config.push_up)[0], make_update(config.push_up, "hard consistency", k=16,
                                                    hard_step=environment.true_step))),
}
results = {}
for letter in VARIANTS:
    name, made = variants[letter]
    results[name] = train(name, *made())

print("\nsummary (final):", flush=True)
for name, (r, t, m) in results.items():
    print(f"  {name:42s} ratios {fmt_r(r)} | true step {fmt_j(t)} | stored model {fmt_j(m)}", flush=True)
