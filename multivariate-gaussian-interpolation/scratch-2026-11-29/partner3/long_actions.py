"""K5: under the random step the noise is added before the maze clips the action to one step, so a longer action
carries less of it. The perfect actor (true time, noiseless step) with its candidates stretched k times, scored as
the variant is scored now (the noiseless best step), layout-01, the random-step run's 50 evaluation tasks."""
from pathlib import Path
import jax
from gcrl import evaluation, runs
from gcrl.actions import searcher
from gcrl.checks import config_of
from gcrl.environment import world
from gcrl.training import environment_of

ROOT = Path("/home/cboost/Cboost/Experiments/multivariate-gaussian-interpolation")
record = next(f for f in runs.records(ROOT) if f["id"] == runs.known(ROOT, "20261128-231917-random-step-now"))
config = config_of(record)
noisy = environment_of(record["layout"], config)
plain = world(record["layout"], config.step_length, config.max_steps)
score = evaluation.make_scoring(config, noisy)
base = searcher(plain.true_steps, plain.true_step, plain.step_scale, 64, True, 1)
for k in (1, 2, 4, 10, 100):
    act = lambda o, g, k=k: k * base(o, g)
    J, Jr = jax.jit(lambda: score(act))()
    print(f"actions x{k}: J {float(J):.4f} J^record {float(Jr):.4f}", flush=True)
