"""Operations per step of the present agent on layout-01 with dead actions (4 action dimensions) at search_rounds 0, 2, 4."""
import dataclasses
import gcrl
from gcrl import operations
from gcrl.environment import maze
from gcrl.methods import METHODS
base = METHODS["quasimetric-model"].config(
    environments=1, max_steps=0, random_steps=0, commanded_goals="untried", random_action_probability=0.0,
    act_by_search=16, graph_landmarks=256, graph_every=100, policy_training=False, graph_time="smooth", lrta=True,
    graph_softness=0.5, early_tries=True, excursions=True, learn_start=250, gradient_every=5, model_consistency=4,
    steps=4000, variant="dead-actions")
environment = maze("layout-01", base.step_length, 0, "dead-actions")
for rounds in (0, 2, 4):
    found = operations.count(dataclasses.replace(base, search_rounds=rounds), environment)
    print(f"search_rounds {rounds}: {found['per_step']:.3e} per step, acting {found['acting_per_step']:.3e}", flush=True)
