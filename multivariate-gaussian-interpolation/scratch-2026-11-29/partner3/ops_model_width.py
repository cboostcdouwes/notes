"""(a): operations per environment step of the present agent on layout-03 with a smaller step model and more
frequent gradient steps (`operations.count`, on the CPU)."""
from dataclasses import replace
from pathlib import Path

from gcrl import operations, runs
from gcrl.checks import config_of
from gcrl.training import environment_of

ROOT = Path("/home/cboost/Cboost/Experiments/multivariate-gaussian-interpolation")
record = next(f for f in runs.records(ROOT) if f["id"] == runs.known(ROOT, "20261129-023635-mdefault-03-s1-main"))
base = config_of(record)
env = environment_of(record["layout"], base)
for every in (5, 4, 3):
    for hidden in ((), (128, 128), (64, 64)):
        config = replace(base, gradient_every=every, model_hidden=hidden)
        found = operations.count(config, env)
        print(f"gradient every {every}, step model {hidden or base.hidden}: {found['per_step']:.3g} per step "
              f"(acting {found['acting_per_step']:.3g})", flush=True)
