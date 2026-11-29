import jax, jax.numpy as jnp, numpy as np
import sys; sys.path.insert(0, sys.argv[1])
from dubins_probe import ENV, CONFIG, TRUE, STEP, candidates
from gcrl import evaluation
starts, goals = evaluation.tasks(CONFIG, ENV)
keys = jax.vmap(lambda key: jax.random.fold_in(key, 1))(evaluation.task_keys(CONFIG))
def act(o, g):
    w = candidates(o, g); after = jax.vmap(lambda a: STEP(o, a))(w)
    return w[jnp.argmin(jax.vmap(lambda x: TRUE(x, g))(after))]
i = 3
start = jax.tree.map(lambda l: l[i], starts)
states = evaluation.rollout(ENV, act, start, goals[i], keys[i], 40)
print(type(states).__name__, states._fields, np.asarray(states.position)[:6])
print(np.round(np.asarray(jax.vmap(lambda s: ENV.cost(s, goals[i]))(states)) / 0.5, 2))
