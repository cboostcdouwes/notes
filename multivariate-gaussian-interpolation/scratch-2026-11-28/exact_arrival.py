"""Offline, Dubins: plan a path that lands on the goal's pose and follow it. Each plan holds three of 8 actions in
turn over H steps (switches on a grid); the one whose predicted states come closest to the goal (observation space)
is fine-tuned by Adam on its actions so its closest state lands on the goal, then followed to that state, after
which the car plans again. J and the end cost on the first evaluation runs, with the true and the learned step."""
import os, sys
from dataclasses import replace
from pathlib import Path
import jax, jax.numpy as jnp, numpy as np, optax
from gcrl import runs, checks, evaluation, step_model, actions
from gcrl.environment import world

ROOT = Path("/home/cboost/Cboost/Experiments/multivariate-gaussian-interpolation")
H, GRID, ITERATIONS, RATE = (int(os.environ.get("H", 24)), int(os.environ.get("GRID", 4)),
                             int(os.environ.get("ITERATIONS", 300)), float(os.environ.get("RATE", 0.03)))
RUNS = int(os.environ.get("RUNS", 20))
record = next(r for r in runs.records(ROOT) if r["id"].endswith(sys.argv[1]))
member = int(sys.argv[2])
config = replace(checks.config_of(record), eval_runs=RUNS)
env = world(record["layout"], config.step_length, 0)
with np.load(sorted((runs.tier_folder(ROOT, "large", record["id"]) / "networks").glob("*.npz"))[-1]) as arrays:
    stored = runs.networks_from(dict(arrays))
nets = {k: [(jnp.asarray(w[member]), jnp.asarray(b[member])) for w, b in v] for k, v in stored.items()}
predicted = step_model.after(config, env)
learned_step = lambda s, a: predicted(nets["model"], s, a)
angles = jnp.linspace(0, 2 * jnp.pi, 8, endpoint=False)
eight = jnp.stack([jnp.cos(angles), jnp.sin(angles)], axis=-1)
cuts = [(a, b) for a in range(0, H + 1, GRID) for b in range(a, H + 1, GRID)]
plans = jnp.asarray([(i, j, k, a, b) for i in range(8) for j in range(8) for k in range(8) for a, b in cuts])
optimiser = optax.adam(RATE)


def planner(step):
    def path(observation, chosen):
        return jax.lax.scan(lambda state, a: (step(state, a), step(state, a)), observation, chosen)[1]

    def plan(observation, goal):
        held = lambda p: jax.vmap(lambda t: jnp.where(t < p[3], eight[p[0]], jnp.where(t < p[4], eight[p[1]],
                                                                                          eight[p[2]])))(jnp.arange(H))
        def closest(p):
            gaps = jnp.linalg.norm(path(observation, held(p)) - goal, axis=-1) + 1e-3 * jnp.arange(H)
            return jnp.min(gaps), jnp.argmin(gaps)
        found, when = jax.lax.map(closest, plans, batch_size=int(os.environ.get("BATCH", 128)))
        best = jnp.argmin(found)
        until = when[best]
        miss = lambda chosen: jnp.sum((path(observation, chosen)[until] - goal) ** 2)

        def descend(carried, _):
            chosen, state = carried
            updates, state = optimiser.update(jax.grad(miss)(chosen), state)
            chosen = optax.apply_updates(chosen, updates)
            return (chosen / jnp.maximum(1.0, jnp.linalg.norm(chosen, axis=-1, keepdims=True)), state), None

        start = held(plans[best])
        fine = jax.lax.scan(descend, (start, optimiser.init(start)), None, length=ITERATIONS)[0][0]
        return fine, until, jnp.sqrt(miss(fine))

    def act(observation, goal, memory):
        kept, until, taken, _ = memory
        fresh, fresh_until, missed = plan(observation, goal)
        again = taken > until
        kept = jnp.where(again, fresh, kept)
        until = jnp.where(again, fresh_until, until)
        missed = jnp.where(again, missed, memory[3])
        taken = jnp.where(again, 0, taken)
        return kept[jnp.minimum(taken, H - 1)], (kept, until, taken + 1, missed)

    return actions.Remembering(lambda goal: (jnp.zeros((H, 2)), jnp.asarray(-1), jnp.asarray(0), jnp.asarray(0.0)), act)


starts, goals = evaluation.tasks(config, env)
for name, step in [(n, f) for n, f in (("true step", env.true_step), ("learned step", learned_step)) if n in os.environ.get("STEPS", "true step,learned step")]:
    policy = planner(step)

    @jax.jit
    def one(start, goal):
        states = evaluation.rollout(env, policy, start, goal, jax.random.PRNGKey(0), config.horizon)
        J, _ = evaluation.run_scores(env, start, goal, states)
        return J, env.cost(jax.tree.map(lambda x: x[-1], states), goal), jnp.min(jax.vmap(lambda s: env.cost(s, goal))(states))
    found = [one(jax.tree.map(lambda x: x[r], starts), goals[r]) for r in range(RUNS)]
    J, end, lowest = (np.asarray([f[i] for f in found]) for i in range(3))
    print(f"{name}: J {J.mean():.3f}; cost at the end median {np.median(end):.2f}, lowest on the way median "
          f"{np.median(lowest):.2f}; runs ending within 0.5 of the goal {np.mean(end < 0.5):.2f}", flush=True)
