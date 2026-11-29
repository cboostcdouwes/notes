"""Card T20: one member, one variant of `gcrl rescore` at a time (the whole rescore of a 2-member run with several
variants outgrew 6 GB on the Dubins car and box3): the run's last networks of MEMBER, acting as trained or with the
settings of VARIANT (SETTING=VALUE,...), cells built from the member's recorded experience where the variant asks for
them; J and J^record over 50 evaluation runs.

    offline.sh uv run python <this file> RUN MEMBER [VARIANT]
"""
import sys
from dataclasses import replace

import gcrl  # noqa: F401

import jax
import jax.numpy as jnp
import numpy as np

from gcrl import checks, evaluation, learner, runs
from gcrl.cli import variants_of
from gcrl.training import environment_of

RUN, MEMBER = sys.argv[1], int(sys.argv[2])
VARIANT = sys.argv[3] if len(sys.argv) > 3 else ""
root = runs.repository(runs.working_tree())
record = next(found for found in runs.records(root) if found["id"] == runs.known(root, RUN))
config = checks.config_of(record)
used = replace(config, **next(iter(variants_of([VARIANT]).values()))) if VARIANT else config
environment = environment_of(record["layout"], config)
folder = runs.tier_folder(root, "large", runs.with_outputs(root, record)) / "networks"
step = sorted(int(file.stem) for file in folder.glob("*.npz"))[-1]
with np.load(folder / f"{step:07d}.npz") as arrays:
    stored = runs.networks_from(dict(arrays))
networks = {key: [(jnp.asarray(w[MEMBER]), jnp.asarray(b[MEMBER])) for w, b in layers] for key, layers in stored.items()}
if used.graph_cells and not config.graph_cells:
    networks["cells"] = checks.recorded_cells(root, RUN, used, environment, networks, MEMBER, step)
score = evaluation.make_scoring(used, environment)
J, Jr = jax.jit(lambda: score(learner.acting_policy(used, environment, networks)))()
print(f"{RUN} member {MEMBER} at {step}, {VARIANT or 'as trained'}: J {float(J):.3f} J^record {float(Jr):.3f}",
      flush=True)
