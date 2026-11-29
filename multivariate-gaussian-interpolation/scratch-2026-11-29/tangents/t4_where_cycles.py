"""Card T4: where acting over the cell time ("cells" routes) cycles: per evaluation run of a rescore with the variant,
the true steps to the goal at each cycle (back where it was two steps before, after moving), against as-trained.

    systemd-run --user --scope -p MemoryMax=6G -p MemorySwapMax=0 uv run python <this file> RUN [SETTING=VALUE,...]
"""
import sys
from dataclasses import replace

import gcrl  # noqa: F401

import jax
import jax.numpy as jnp
import numpy as np

from gcrl import checks, evaluation, learner, runs
from gcrl.training import environment_of

RUN = sys.argv[1]
from gcrl.cli import variants_of  # noqa: E402
variant = variants_of([sys.argv[2] if len(sys.argv) > 2 else "graph_cells=0.5,graph_cells_routes=cells"])
root = runs.repository(runs.working_tree())
record = next(found for found in runs.records(root) if found["id"] == runs.known(root, RUN))
config = checks.config_of(record)
environment = environment_of(record["layout"], config)
folder = runs.tier_folder(root, "large", runs.with_outputs(root, record)) / "networks"
step = sorted(int(file.stem) for file in folder.glob("*.npz"))[-1]
with np.load(folder / f"{step:07d}.npz") as arrays:
    stored = runs.networks_from(dict(arrays))
networks = {key: [(jnp.asarray(w[0]), jnp.asarray(b[0])) for w, b in layers] for key, layers in stored.items()}
score = evaluation.make_scoring(config, environment, checks.SHOWN_RUNS)
true = jax.jit(jax.vmap(environment.true_steps, (0, None)))
for name, changed in (("as trained", {}), *variant.items()):
    used = replace(config, **changed)
    nets = dict(networks)
    if used.graph_cells:
        nets["cells"] = checks.recorded_cells(root, RUN, used, environment, nets, 0, step)
    J, Jr, shown = jax.jit(lambda: score(learner.acting_policy(used, environment, nets)))()
    starts, paths, goals = np.asarray(shown["start"]), np.asarray(shown["observations"]), np.asarray(shown["goal"])
    at_cycle, first_true, lost = [], [], []
    for start, path, goal in zip(starts, paths, goals):
        path = np.concatenate([start[None], path])[:, :2]
        steps = np.asarray(true(jnp.asarray(path), jnp.asarray(goal)))
        first_true.append(steps[0])
        for t in range(2, len(path)):
            if np.linalg.norm(path[t] - path[t - 2]) < 0.02 and np.linalg.norm(path[t - 1] - path[t - 2]) > 0.05:
                at_cycle.append(steps[t])
        lost.append(steps.min())
    at_cycle = np.array(at_cycle)
    print(f"{name}: J {float(J):.3f} J^record {float(Jr):.3f}; cycle events {len(at_cycle)}; true steps to the goal at "
          f"them: quantiles 10/50/90 % {np.round(np.quantile(at_cycle, [0.1, 0.5, 0.9]), 1) if len(at_cycle) else '-'}; "
          f"share within 1, 3 steps {np.mean(at_cycle <= 1) if len(at_cycle) else 0:.2f}, "
          f"{np.mean(at_cycle <= 3) if len(at_cycle) else 0:.2f}; runs never within a step {np.mean(np.array(lost) > 1):.2f}")
