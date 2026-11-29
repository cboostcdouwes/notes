"""How a run's evaluation paths end against their area goals: per run, the first step inside, how many steps of the
last 20 are inside, whether it left after entering; the stored networks as trained."""
import sys
import jax, jax.numpy as jnp, numpy as np
import gcrl
from gcrl import runs, evaluation, learner
from gcrl.checks import config_of
from gcrl.training import environment_of
from gcrl.environment import holds

run = sys.argv[1]
root = runs.repository(runs.working_tree())
record = next(r for r in runs.records(root) if r["id"] == runs.known(root, run))
config = config_of(record)
env = environment_of(record["layout"], config)
folder = runs.tier_folder(root, "large", runs.with_outputs(root, record)) / "networks"
with np.load(sorted(folder.glob("*.npz"))[-1]) as arrays:
    stored = runs.networks_from(dict(arrays))
networks = {key: [(jnp.asarray(w[0]), jnp.asarray(b[0])) for w, b in layers] for key, layers in stored.items()}
score = evaluation.make_scoring(config, env, 50)
J, JR, shown = jax.jit(lambda: score(learner.acting_policy(config, env, networks)))()
obs, goals = np.asarray(shown["observations"]), np.asarray(shown["goal"])
inside = np.asarray(jax.vmap(jax.vmap(lambda o, g: holds(env.goal, o, g), (0, None)))(jnp.asarray(obs), jnp.asarray(goals)))
first = [int(np.argmax(r)) if r.any() else None for r in inside]
entered = sum(f is not None for f in first)
left = sum(1 for r, f in zip(inside, first) if f is not None and not r[f:].all())
end_in = inside[:, -1].mean()
print(run, "J", float(J), "J^record", float(JR), "entered", entered, "/ 50; left after entering", left,
      "; inside at the end", end_in.round(2), "; median first entry", np.median([f for f in first if f is not None]))
print("share of steps inside after first entry", np.mean([r[f:].mean() for r, f in zip(inside, first) if f is not None]).round(2))
