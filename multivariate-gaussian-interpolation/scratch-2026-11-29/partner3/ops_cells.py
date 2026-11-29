"""D-cells: where the walked cells' operations go on layout-03: acting per step, a build of the cells (counted as it
runs) and its share per step (once every `graph_every` gradient steps, a gradient step every `gradient_every`)."""
from pathlib import Path

import jax

from gcrl import graph, learner, operations, runs
from gcrl.checks import config_of
from gcrl.training import environment_of

ROOT = Path("/home/cboost/Cboost/Experiments/multivariate-gaussian-interpolation")
record = next(f for f in runs.records(ROOT) if f["id"] == runs.known(ROOT, "20261129-040126-cells-03-s0123"))
config = config_of(record)
env = environment_of(record["layout"], config)
with jax.default_device(jax.devices("cpu")[0]):
    pieces = learner.make_pieces(config, env)
    one = pieces.init(jax.random.PRNGKey(0))
    learned = dict(zip(learner.assemble(config, env).parts, one.learned))
    build = graph.cells_operations(config, env, operations.flops, learned["time_to_goal"].encoder)
per_step = build / config.graph_every / config.gradient_every
print(f"graph_every {config.graph_every}, gradient_every {config.gradient_every}, capacity {graph.CELL_CAPACITY}: one "
      f"build of the cells {build:.3g}, per environment step {per_step:.3g}")
