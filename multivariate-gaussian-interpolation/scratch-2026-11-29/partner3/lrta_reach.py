"""K6h offline: the door's runs sit in the learned time's dip at the door's line (4 of 50 runs, 79 % of J^record,
22 of 40 steps on the line; `door_runs.log`). LRTA* fills a dip one place of `LRTA_REACH` (half a step) at a time.
Here each run's stored networks are scored as trained with a wider reach, so a raise covers more of the dip."""
import sys
from pathlib import Path

import jax
import jax.numpy as jnp
import numpy as np

from gcrl import evaluation, graph, learner, runs
from gcrl.checks import config_of
from gcrl.training import environment_of

ROOT = Path("/home/cboost/Cboost/Experiments/multivariate-gaussian-interpolation")
REACHES = [float(r) for r in sys.argv[2].split(",")] if len(sys.argv) > 2 else [0.5, 1.0, 2.0]
for run in sys.argv[1].split(","):
    record = next(found for found in runs.records(ROOT) if found["id"] == runs.known(ROOT, run))
    config = config_of(record)
    env = environment_of(record["layout"], config)
    folder = runs.tier_folder(ROOT, "large", runs.with_outputs(ROOT, record)) / "networks"
    last = sorted(int(file.stem) for file in folder.glob("*.npz"))[-1]
    with np.load(folder / f"{last:07d}.npz") as arrays:
        stored = runs.networks_from(dict(arrays))
    networks = {key: [(jnp.asarray(w[0]), jnp.asarray(b[0])) for w, b in layers] for key, layers in stored.items()}
    score = evaluation.make_scoring(config, env)
    found = []
    for reach in REACHES:
        graph.LRTA_REACH = reach
        J, Jr = jax.jit(lambda: score(learner.acting_policy(config, env, networks)))()
        found.append(f"reach {reach}: J {float(J):.4f} J^record {float(Jr):.4f}")
    print(f"{run} at {last}: " + "; ".join(found), flush=True)
