"""Rescore stored runs' networks with J^reach under the old rule (a single best step lands on the goal) and the
new one (the cost is at most `reach`), in the same evaluation pass. Writes one JSON line per (run, step, member)."""
import json
import sys
from pathlib import Path

import jax
import jax.numpy as jnp
import numpy as np

from gcrl import evaluation, learner, runs
from gcrl.checks import config_of
from gcrl.environment import world

RUNS = {  # run: steps (None = every stored one)
    "20261128-142805-worlds-dubins": None, "20261128-145845-dubins-near-goal": None,
    "20261128-150734-dubins-every-step": None, "20261128-150801-dubins-long": None,
    "20261128-155204-dubins-search-32": None, "20261128-141811-worlds-reeds-shepp": None,
    "20261128-141733-worlds-headwind": "last", "20261128-034709-budget-every-5": "last",
}
out = Path(sys.argv[1])
done = set()
if out.exists():
    done = {(r["run"], r["step"]) for r in map(json.loads, out.read_text().splitlines())}
root = runs.repository(runs.working_tree())
records = {r["id"]: r for r in runs.records(root)}

for run, which in RUNS.items():
    record = records[run]
    config = config_of(record)
    env = world(record["layout"], config.step_length, config.max_steps, config.variant)
    starts, goals = evaluation.tasks(config, env)
    keys = jax.vmap(lambda key: jax.random.fold_in(key, 1))(evaluation.task_keys(config))

    def one_run(start, goal, key, act):
        states = evaluation.rollout(env, act, start, goal, key, config.horizon)
        after = jax.vmap(lambda s: env.cost(s, goal))(states)
        before = jnp.concatenate([env.cost(start, goal)[None], after[:-1]])
        origins = jax.tree.map(lambda f, r: jnp.concatenate([f[None], r[:-1]]), start, states)
        best = jax.vmap(lambda s, c: env.best_cost(s, goal, c))(origins, before)
        played = after - best
        old = jnp.cumsum(best == 0.0) > 0
        new = jnp.cumsum(before <= env.reach) > 0
        return (jnp.mean(played), jnp.mean(jnp.where(old, 0.0, played)), jnp.mean(jnp.where(new, 0.0, played)),
                jnp.min(after))

    @jax.jit
    def score(networks):
        act = learner.acting_policy(config, env, networks)
        f = lambda task: one_run(*task, act)
        if config.graph_landmarks:
            per = jax.lax.map(f, (starts, goals, keys), batch_size=evaluation.SCORED_AT_ONCE)
        else:
            per = jax.vmap(f)((starts, goals, keys))
        return [jnp.mean(x) for x in per[:3]] + [jnp.median(per[3])]

    folder = runs.tier_folder(root, "large", runs.with_outputs(root, record)) / "networks"
    stored = sorted(int(f.stem) for f in folder.glob("*.npz"))
    steps = stored[-1:] if which == "last" else stored
    for step in steps:
        if (run, step) in done:
            continue
        with np.load(folder / f"{step:07d}.npz") as arrays:
            nets = runs.networks_from(dict(arrays))
        members = next(iter(nets.values()))[0][0].shape[0]
        rows = []
        for member in range(members):
            networks = {k: [(jnp.asarray(w[member]), jnp.asarray(b[member])) for w, b in layers]
                        for k, layers in nets.items()}
            J, old, new, closest = map(float, score(networks))
            rows.append({"run": run, "step": step, "member": member, "J": J, "J^reach old": old,
                         "J^reach new": new, "closest median": closest})
        with out.open("a") as f:
            for row in rows:
                f.write(json.dumps(row) + "\n")
        print(run, step, [(round(r["J"], 3), round(r["J^reach old"], 3), round(r["J^reach new"], 3)) for r in rows],
              flush=True)
