"""In-budget cells: does acting over cells whose embeddings and edges come from an older time-to-goal hurt? In training
the cells (their walked edges' learned times and their centres' embeddings, `Cells.marks`) are those of the last
build, up to `graph_every` gradient steps old, while the search embeds its state and goal with the current network.
Rescored on a run's last networks with cells built from its recorded experience (up to the last step) by the networks
of an earlier evaluation, AGO evaluations back, against cells built by the last networks.

    systemd-run --user --scope -p MemoryMax=6G -p MemorySwapMax=0 uv run python <this file> RUN [AGO ...]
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
AGOS = [int(a) for a in sys.argv[2:]] or [0, 1, 2]
root = runs.repository(runs.working_tree())
record = next(found for found in runs.records(root) if found["id"] == runs.known(root, RUN))
config = replace(checks.config_of(record), graph_cells=0.5)
environment = environment_of(record["layout"], config)
folder = runs.tier_folder(root, "large", runs.with_outputs(root, record)) / "networks"
stored_at = sorted(int(file.stem) for file in folder.glob("*.npz"))


def networks_at(index):
    with np.load(folder / f"{stored_at[index]:07d}.npz") as arrays:
        stored = runs.networks_from(dict(arrays))
    return {key: [(jnp.asarray(w[0]), jnp.asarray(b[0])) for w, b in layers] for key, layers in stored.items()
            if key != "cells"}


last = networks_at(-1)
score = evaluation.make_scoring(config, environment, checks.SHOWN_RUNS)
for ago in AGOS:
    older = networks_at(-1 - ago)
    cells = checks.recorded_cells(root, RUN, config, environment, older, 0, stored_at[-1])
    J, Jr, _ = jax.jit(lambda: score(learner.acting_policy(config, environment, {**last, "cells": cells})))()
    print(f"{RUN}: cells built by the networks of step {stored_at[-1 - ago]} (the search's: {stored_at[-1]}): "
          f"J {float(J):.3f} J^record {float(Jr):.3f}", flush=True)
