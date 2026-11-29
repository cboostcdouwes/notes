"""Operations per step of the present agent on layout-03 at gradient steps every 5, 3 and 2 advances, with the
time-to-goal's model consistency on and off (its share of a gradient step)."""
import dataclasses
import gcrl
from gcrl import operations
from gcrl.environment import world
from gcrl.methods import METHODS
base = METHODS["quasimetric-model"].config(
    environments=1, max_steps=0, random_steps=0, commanded_goals="untried", random_action_probability=0.0,
    act_by_search=16, graph_landmarks=256, graph_every=100, policy_training=False, graph_time="smooth", lrta=True,
    graph_softness=0.5, early_tries=True, excursions=True, learn_start=250, gradient_every=5, model_consistency=4,
    steps=12000)
environment = world("layout-03", base.step_length, 0)
for every in (5, 3, 2):
    for consistency in (4, 0):
        found = operations.count(dataclasses.replace(base, gradient_every=every, model_consistency=consistency),
                                 environment)
        print(f"every {every}, model_consistency {consistency}: {found['per_step']:.3e} per step, acting "
              f"{found['acting_per_step']:.3e}", flush=True)
print("cheaper consistency at every 3:", flush=True)
for consistency, part in ((4, 2), (2, 1), (2, 2), (4, 3), (2, 3)):
    found = operations.count(dataclasses.replace(base, gradient_every=3, model_consistency=consistency,
                                                 consistency_part=part), environment)
    print(f"every 3, model_consistency {consistency}, consistency_part {part}: {found['per_step']:.3e} per step",
          flush=True)
