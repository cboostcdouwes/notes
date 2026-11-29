"""Card T19 (K17, momentum's acting half), offline: where does acting lose under momentum with areas? (Built on
t13_lookahead.py's fitting.) For the run as trained and with towers fitted to the true time, per evaluation run: whether
it enters its area, when first, whether it leaves again and for how many steps, its speed (|velocity| in full steps)
before arriving, and its steps against the true time from the start (value iteration). Then a settling variant
(`settle_steps`, acting only) for both. Below, T13's notes.

Card T13, offline: does a two-step search plan momentum's braking where one step cannot? On a momentum + areas
run's stored networks (member MEMBER), acting by search over its learned step model with
  - the learned time to an area, or the same towers fitted to the true time (partner 2's `p2/momentum_fit.py`: the
    value iteration of `p2/momentum_truth.py`, GOALS areas (120) x 1,024 of the run's states, FIT_STEPS Adam steps);
  - depth 1: the agent's own one-step search (`actions.searcher`, its candidates: `act_by_search` directions at
    `search_lengths` lengths), no LRTA*;
  - depth 2: the BEAM candidates of least time after one step each expanded by the same candidates; an action's value
    is 0 if its first step holds the area, else one step plus the least time after the second.
Scored as trained runs are (`evaluation.make_scoring`, the position score, 50 runs), against the run as trained (its
LRTA* over the graph); operations per act call by `operations.flops`.

    systemd-run --user --scope -p MemoryMax=6G -p MemorySwapMax=0 uv run python <this file> RUN [MEMBER] [FIT_STEPS]
"""
import os
import sys
from dataclasses import replace

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import gcrl  # noqa: F401

import jax
import jax.numpy as jnp
import numpy as np
import optax

import momentum_truth_small as truth
from gcrl import evaluation, learner, networks, operations, runs, time_to_area
from gcrl.actions import candidates, searcher
from gcrl.checks import config_of
from gcrl.training import environment_of

RUN = sys.argv[1]
MEMBER = int(sys.argv[2]) if len(sys.argv) > 2 else 0
FIT_STEPS = int(sys.argv[3]) if len(sys.argv) > 3 else 10_000
BEAM = 4
root = runs.repository(runs.working_tree())
record = next(r for r in runs.records(root) if r["id"] == runs.known(root, RUN))
config = config_of(record)
environment = environment_of(record["layout"], config)
folder = runs.tier_folder(root, "large", runs.with_outputs(root, record)) / "networks"
with np.load(sorted(folder.glob("*.npz"))[-1]) as arrays:
    stored = runs.networks_from(dict(arrays))
trained = {key: [(jnp.asarray(w[MEMBER]), jnp.asarray(b[MEMBER])) for w, b in layers] for key, layers in stored.items()}
seen = runs.experience(root, RUN)["position"][MEMBER, :, 0].astype(np.float32)
scale = float(environment.step_scale)
print(f"{RUN} member {MEMBER}: variant {config.variant}, goal map {config.goal_map}, act_by_search "
      f"{config.act_by_search}, search_lengths {config.search_lengths}", flush=True)

# towers fitted to the true time, as partner 2's momentum_fit.py
GOALS, PER_GOAL = int(os.environ.get("GOALS", 120)), 1024
rng = np.random.default_rng(0)
goals = np.asarray(jax.vmap(environment.goal.draw_task)(jax.random.split(jax.random.PRNGKey(7), GOALS))[1])
states, asked, targets = [], [], []
for g in goals:
    times = np.asarray(truth.true_time(jnp.asarray(g, jnp.float32)))
    pick = seen[rng.integers(0, len(seen), PER_GOAL)]
    t = times[np.asarray(truth.cell_of(jnp.asarray(pick[:, :2]), jnp.asarray(pick[:, 2:])))]
    keep = np.isfinite(t) & (t > 0)
    states.append(pick[keep]); asked.append(np.repeat(g[None], keep.sum(), 0)); targets.append(t[keep])
states, asked, targets = (jnp.asarray(np.concatenate(x)) for x in (states, asked, targets))
time_of = time_to_area.asker(config, environment)
keys = jax.random.split(jax.random.PRNGKey(1), 3)
towers = {time_to_area.NAMES[0]: networks.init(keys[0], [environment.observation_low.shape[0], *config.hidden,
                                                          time_to_area.EMBEDDING]),
          time_to_area.NAMES[1]: networks.init(keys[1], [goals.shape[1], *config.hidden, time_to_area.EMBEDDING]),
          time_to_area.NAMES[2]: networks.init(keys[2], [3 * time_to_area.EMBEDDING, *time_to_area.HEAD, 1])}
optimiser = optax.adam(config.learning_rate)
opt_state = optimiser.init(towers)


@jax.jit
def fit(towers, opt_state, key):
    pick = jax.random.randint(key, (config.batch_size,), 0, targets.shape[0])
    loss = lambda towers: jnp.mean((jax.vmap(time_of(towers))(states[pick], asked[pick]) - targets[pick]) ** 2)
    value, grads = jax.value_and_grad(loss)(towers)
    updates, opt_state = optimiser.update(grads, opt_state)
    return optax.apply_updates(towers, updates), opt_state, value


key = jax.random.PRNGKey(2)
for number in range(FIT_STEPS):
    key, step_key = jax.random.split(key)
    towers, opt_state, value = fit(towers, opt_state, step_key)
print(f"fitted towers: {len(targets)} pairs, squared error {float(value):.3f} steps^2", flush=True)

from gcrl.environment import holds

score = evaluation.make_scoring(config, environment, config.eval_runs)
learned_towers = {name: trained[name] for name in time_to_area.NAMES}
goal_map = environment.goal


TRUE_TIMES = {}


def report(name, used, acting):
    J, Jr, shown = jax.jit(lambda: score(learner.acting_policy(acting, environment, used)))()
    starts, paths, goals = np.asarray(shown["start"]), np.asarray(shown["observations"]), np.asarray(shown["goal"])
    record = np.asarray(shown["shortfall_on_record"])
    entered, left, late, speeds, never_close, ratio = [], [], [], [], [], []
    for start, path, goal, cost in zip(starts, paths, goals, record):
        path = np.concatenate([start[None], path])
        inside = np.asarray(jax.vmap(lambda o: holds(goal_map, o, jnp.asarray(goal)))(jnp.asarray(path)))
        key = tuple(np.round(goal, 5))
        if key not in TRUE_TIMES:  # the evaluation's goals are the same for every acting rule: one value iteration each
            TRUE_TIMES[key] = np.asarray(truth.true_time(jnp.asarray(goal, jnp.float32)))
        times = TRUE_TIMES[key]
        cells = np.asarray(truth.cell_of(jnp.asarray(path[:, :2]), jnp.asarray(path[:, 2:])))
        true_start = times[cells[0]]
        if inside.any():
            first = int(np.argmax(inside))
            entered.append(True)
            left.append(int((~inside[first:]).sum()))
            ratio.append(first / max(true_start, 1))
            speeds.append(np.median(np.linalg.norm(path[:first + 1, 2:], axis=-1)) if first else np.nan)
        else:
            entered.append(False)
            never_close.append(float(np.min(times[cells])))
            speeds.append(np.median(np.linalg.norm(path[:, 2:], axis=-1)))
    entered = np.asarray(entered)
    print(f"{name}: J {float(J):.3f} J^record {float(Jr):.3f}; entered {entered.sum()}/{len(entered)}; of those, left "
          f"again {np.sum(np.asarray(left) > 0)} (median steps outside after entering {np.median(left) if left else 0:.0f}); "
          f"steps to first entry / true time median {np.median(ratio) if ratio else float('nan'):.2f}; speed before "
          f"arriving median {np.nanmedian(speeds):.2f} full steps; never entered: closest true time median "
          f"{np.median(never_close) if never_close else float('nan'):.1f}; J^record of entered runs "
          f"{record[entered].mean() if entered.any() else 0:.3f}, of the others {record[~entered].mean() if (~entered).any() else 0:.3f}",
          flush=True)


settling = replace(config, settle_steps=4, settle_within=0.5)
fitted = {**trained, **towers}
for name, used, acting in (("as trained", trained, config), ("fitted towers", fitted, config),
                           ("as trained, settle 4 within 0.5", trained, settling),
                           ("fitted towers, settle 4 within 0.5", fitted, settling)):
    report(name, used, acting)
