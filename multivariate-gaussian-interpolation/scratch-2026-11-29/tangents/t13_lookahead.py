"""Card T13, offline: does a two-step search plan momentum's braking where one step cannot? On a momentum + areas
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

step = learner._step(config, environment, trained)
lengths = config.search_lengths


def depth_two(time):
    def act(observation, goal):
        first = candidates(observation, goal, scale, config.act_by_search, False, lengths)
        after = jax.vmap(lambda action: step(observation, action))(first)
        now = jax.vmap(lambda state: time(state, goal))(after)
        beam = jnp.argsort(now)[:BEAM]

        def best_after(state):
            second = candidates(state, goal, scale, config.act_by_search, False, lengths)
            return jnp.min(jax.vmap(lambda action: time(step(state, action), goal))(second))

        later = 1.0 + jax.vmap(best_after)(after[beam])
        value = jnp.where(now[beam] <= 0.0, 0.0, later)
        return first[beam][jnp.argmin(value)]
    return act


score = evaluation.make_scoring(config, environment, config.eval_runs)
learned_time = time_of({name: trained[name] for name in time_to_area.NAMES})
fitted_time = time_of(towers)
policies = {"as trained (LRTA* over the graph)": learner.acting_policy(config, environment, trained)}
for name, time in (("learned time", learned_time), ("fitted time", fitted_time)):
    policies[f"{name}, depth 1"] = searcher(time, step, scale, config.act_by_search, False, lengths)
    policies[f"{name}, depth 2 (beam {BEAM})"] = depth_two(time)
observation, goal = jnp.asarray(seen[0]), jnp.asarray(goals[0], jnp.float32)
for name, policy in policies.items():
    J, Jr, _ = jax.jit(lambda: score(policy))()
    if hasattr(policy, "act"):
        cost = float("nan")
    else:
        cost = operations.flops(policy, observation, goal)
    print(f"{name:40s} J {float(J):.3f} J^record {float(Jr):.3f}  operations per act {cost:.3g}", flush=True)
