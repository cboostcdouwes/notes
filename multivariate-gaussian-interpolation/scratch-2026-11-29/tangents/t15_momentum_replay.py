"""Card T15, offline replay: does momentum's time to an area stay short because of the step model in its consistency
targets, as layout-03's time-to-goal does (finding 214)?

Replays the time-to-area part's own update (`time_to_area.make(config, environment).update`: hindsight bound,
consistency through a step, push-up) on batches drawn from a momentum + areas run's recorded experience (member
MEMBER) as the ring store draws them, the store growing as in the run (gradient step g draws from the first
learn_start + gradient_every g + 1 steps). Fresh towers, the same keys for every variant. Variants: the run's stored
step model in the targets, and the true step (`exact_step`). Scores: learned / true (partner 2's value iteration,
`momentum_truth_small.py`) by band of the true time, on AREAS areas drawn as evaluation draws them and PER_AREA of
the run's states each; and J and J^record of acting with the replayed towers in place of the run's (everything else as
trained, its own acting policy).

    systemd-run --user --scope -p MemoryMax=6G -p MemorySwapMax=0 uv run python <this file> RUN [MEMBER] [STEPS]
"""
import os
import sys
from dataclasses import replace

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import gcrl  # noqa: F401

import jax
import jax.numpy as jnp
import numpy as np

import momentum_truth_small as truth
from gcrl import evaluation, learner, runs, step_model, time_to_area
from gcrl.checks import config_of
from gcrl.parts import Batch
from gcrl.training import environment_of

RUN = sys.argv[1]
MEMBER = int(sys.argv[2]) if len(sys.argv) > 2 else 0
STEPS = int(sys.argv[3]) if len(sys.argv) > 3 else 10_000
LOG_EVERY = 2_500
AREAS, PER_AREA = 40, 512
BANDS = ((1, 6), (6, 12), (12, 20), (20, 60))
root = runs.repository(runs.working_tree())
record = next(r for r in runs.records(root) if r["id"] == runs.known(root, RUN))
config = config_of(record)
environment = environment_of(record["layout"], config)
folder = runs.tier_folder(root, "large", runs.with_outputs(root, record)) / "networks"
with np.load(sorted(folder.glob("*.npz"))[-1]) as arrays:
    stored = runs.networks_from(dict(arrays))
trained = {key: [(jnp.asarray(w[MEMBER]), jnp.asarray(b[MEMBER])) for w, b in layers] for key, layers in stored.items()}
recorded = runs.experience(root, RUN)
assert not recorded["reset"][MEMBER].any(), "drawn as one rollout without resets"
positions = jnp.asarray(recorded["position"][MEMBER, :, 0])
total = positions.shape[0]
capacity = min(config.buffer_steps, config.steps)
print(f"{RUN} member {MEMBER}: {total} steps, variant {config.variant}, goal map {config.goal_map}, "
      f"model_consistency {config.model_consistency}, push_up {config.push_up}, learning rate {config.learning_rate}, "
      f"{STEPS} gradient steps", flush=True)


def batch_of(key, written):
    def one(sample_key):
        step_key, offset_key = jax.random.split(sample_key)
        age = jax.random.randint(step_key, (), 0, jnp.clip(written, 1, capacity))
        at = written - 1 - age
        ahead = 1 + jnp.floor(jnp.log1p(-jax.random.uniform(offset_key)) / jnp.log(config.discount)).astype(jnp.int32)
        later = at + jnp.minimum(ahead, age)
        return (positions[at], positions[later], (later != at).astype(jnp.float32), positions[(at + 1) % total],
                (later - at).astype(jnp.float32))
    states, goals, weights, following, offsets = jax.vmap(one)(jax.random.split(key, config.batch_size))
    return Batch(states, jnp.zeros((config.batch_size, environment.action_dimensions)), goals, weights,
                 (following, goals, offsets))


# held-out: areas drawn as evaluation draws them, the run's states, their true times
rng = np.random.default_rng(0)
seen = np.asarray(positions)
areas = np.asarray(jax.vmap(environment.goal.draw_task)(jax.random.split(jax.random.PRNGKey(7), AREAS))[1])
held_s, held_g, held_t = [], [], []
for area in areas:
    times = np.asarray(truth.true_time(jnp.asarray(area, jnp.float32)))
    pick = seen[rng.integers(0, len(seen), PER_AREA)]
    t = times[np.asarray(truth.cell_of(jnp.asarray(pick[:, :2]), jnp.asarray(pick[:, 2:])))]
    keep = np.isfinite(t) & (t > 0)
    held_s.append(pick[keep]); held_g.append(np.repeat(area[None], keep.sum(), 0)); held_t.append(t[keep])
held_s, held_g, held_t = (np.concatenate(x) for x in (held_s, held_g, held_t))
print(f"held-out: {len(held_t)} pairs over {AREAS} areas, true time median {np.median(held_t):.1f}", flush=True)
time_of = time_to_area.asker(config, environment)
on_held = jax.jit(lambda towers: jax.lax.map(lambda one: time_of(towers)(*one),
                                             (jnp.asarray(held_s), jnp.asarray(held_g)), batch_size=512))


def ratios(towers):
    learned = np.asarray(on_held(towers))
    return "  ".join(f"{lo}-{hi} {np.median((learned / held_t)[(held_t >= lo) & (held_t < hi)]):.2f}"
                     for lo, hi in BANDS)


score = evaluation.make_scoring(config, environment, config.eval_runs)
print(f"stored towers: ratios {ratios({name: trained[name] for name in time_to_area.NAMES})}", flush=True)
held_model = {"step_model": step_model.StepModel(trained["model"], None)}
results = {}
for name, changes in (("stored step model", {}), ("true step", {"exact_step": True})):
    part = time_to_area.make(replace(config, **changes), environment)
    state = part.init(jax.random.PRNGKey(0))

    def one(state, g):
        key = jax.random.fold_in(jax.random.PRNGKey(11), g)
        written = jnp.minimum(total, config.learn_start + config.gradient_every * g + 1)
        return part.update(state, None, batch_of(jax.random.fold_in(key, 0), written), jax.random.fold_in(key, 1),
                           jnp.asarray(True), held_model)[0], None

    stretch = jax.jit(lambda state, start: jax.lax.scan(one, state, start + jnp.arange(LOG_EVERY))[0])
    print(f"\n{name}:", flush=True)
    for start in range(0, STEPS, LOG_EVERY):
        state = jax.block_until_ready(stretch(state, start))
        print(f"  step {start + LOG_EVERY:6d}  learned / true {ratios(state.towers)}", flush=True)
    J, Jr, _ = jax.jit(lambda: score(learner.acting_policy(config, environment, {**trained, **state.towers})))()
    results[name] = (ratios(state.towers), float(J), float(Jr))
    print(f"  final: {results[name][0]} | acting with these towers J {float(J):.3f} J^record {float(Jr):.3f}", flush=True)
J, Jr, _ = jax.jit(lambda: score(learner.acting_policy(config, environment, trained)))()
print(f"\nas trained: J {float(J):.3f} J^record {float(Jr):.3f}", flush=True)
