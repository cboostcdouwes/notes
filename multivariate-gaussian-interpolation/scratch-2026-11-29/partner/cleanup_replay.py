"""Card L5 debug: train the cleanup agent on layout-03 (seed 0) for STEPS steps in-process and look inside: the graph's
edges, how many cross walls, how many of those the stream's passages (`Kept.traversed`) contradict, and how many true
edges they contradict, with the learned time of each."""
import sys

import jax
import jax.numpy as jnp
import numpy as np

from gcrl import graph, learner, time_to_goal
from gcrl.environment import world
from gcrl.methods import METHODS

STEPS = int(sys.argv[1]) if len(sys.argv) > 1 else 3000
config = METHODS["quasimetric-model"].config(
    environments=1, steps=12000, max_steps=0, random_steps=0, commanded_goals="untried", random_action_probability=0.0,
    act_by_search=16, graph_landmarks=256, graph_every=100, policy_training=False, graph_time="smooth", lrta=True,
    graph_softness=0.5, early_tries=True, excursions=True, learn_start=250, gradient_every=5, model_consistency=4,
    edge_cleanup=True)
environment = world("layout-03", config.step_length, 0)
init, advance = learner.make_training(config, environment)
state = init(jax.random.PRNGKey(0))
run = jax.jit(lambda state, first, count: jax.lax.fori_loop(first, first + count,
                                                             lambda n, s: advance(s, n)[0], state), static_argnums=2)
done = 0
for target in range(500, STEPS + 1, 500):
    state = run(state, done, target - done)
    done = target
    parts = dict(zip(learner.assemble(config, environment).parts, state.learned))
    kept = parts["graph"]
    if not bool(kept.built):
        continue
    scale = float(kept.scale)
    emb = jax.vmap(lambda o: time_to_goal.distance(config, environment).embedding(parts["time_to_goal"].encoder, o))
    marks = emb(kept.landmarks)
    between = np.asarray(jax.vmap(jax.vmap(time_to_goal.between, (None, 0)), (0, None))(marks, marks))
    true = np.asarray(jax.vmap(jax.vmap(environment.true_steps, (None, 0)), (0, None))(kept.landmarks, kept.landmarks))
    edge = (between <= graph.RADIUS * scale) & ~np.eye(len(true), dtype=bool)
    worm = edge & (true > between / scale + 3)
    trav = np.asarray(kept.traversed)
    collector = np.asarray(state.explored[3][0])
    cut = np.asarray(graph.contradicted(jnp.asarray(trav), jnp.asarray(between), scale)) & edge
    print(f"step {done}: scale {scale:.2f}; edges {edge.sum()}, wormholes {worm.sum()}; passages known "
          f"{np.isfinite(trav[edge]).mean():.2f} (collector {np.isfinite(collector[edge]).mean():.2f}); contradicted now "
          f"{cut.sum()}: wormholes {(cut & worm).sum()}, true edges {(cut & ~worm).sum()}; "
          f"true edges' passages p50 {np.nanmedian(np.where(np.isfinite(trav), trav, np.nan)[edge & ~worm]):.1f}, "
          f"learned p50 {np.median(between[edge & ~worm]) / scale:.2f} full steps", flush=True)
    w = np.argwhere(worm)[:12]
    print("   wormholes (learned, true, passage):", [(round(float(between[a, b] / scale), 1), round(float(true[a, b]), 1),
                                                    float(trav[a, b])) for a, b in w], flush=True)
    L = np.asarray(kept.landmarks)
    print("   their landmarks:", [(L[a, :2].round(1).tolist(), L[b, :2].round(1).tolist()) for a, b in w[:4]], flush=True)
