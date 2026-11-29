"""Box world: does the present agent (probe.sh's settings) train at all in 3 dimensions? A tiny run, no record."""
import sys
import jax
from gcrl import training
from gcrl.environment import world
from gcrl.methods import METHODS

name = sys.argv[1] if len(sys.argv) > 1 else "box3"
config = METHODS["quasimetric-model"].config(
    environments=1, max_steps=0, random_steps=0, commanded_goals="untried", random_action_probability=0.0,
    act_by_search=16, graph_landmarks=64, graph_every=20, policy_training=False, graph_time="smooth", lrta=True,
    graph_softness=0.5, early_tries=True, excursions=True, learn_start=50, gradient_every=5, model_consistency=4,
    steps=400, evaluations=2, eval_runs=4, hidden=(32, 32))
print("problems:", config.problems())
environment = world(name, config.step_length, config.max_steps)
evaluated = []
training.train_group(training.groups([config])[0], environment, evaluated.append, lambda step, seen: None)
print({k: [round(float(x), 3) for x in v[0:1]] for k, v in evaluated[-1].scores.items()})
