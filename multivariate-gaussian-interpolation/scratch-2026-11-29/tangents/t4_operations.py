"""Card T4: operations per environment step of the probe configuration with and without the walked cells."""
from dataclasses import replace

import gcrl  # noqa: F401

from gcrl import operations, runs, checks
from gcrl.training import environment_of

root = runs.repository(runs.working_tree())
record = next(found for found in runs.records(root) if found["id"] == runs.known(root, "20261128-222123-probe-03"))
config = replace(checks.config_of(record), graph_untrusted=20.0)
environment = environment_of(record["layout"], config)
for name, used in (("as trained", config), ("cells of half a step", replace(config, graph_cells=0.5))):
    counted = operations.count(used, environment)
    print(f"{name}: per step {counted['per_step']:.3e}, acting per step {counted['acting_per_step']:.3e}")
