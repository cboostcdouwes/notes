"""Card T4: which change to the cell routes lost layout-03's gain (0.037 -> 0.135): rescore probe-03 with routes
through cells under each combination, by patching the graph module's constants and the confirmed-edge builder.

    systemd-run --user --scope -p MemoryMax=6G -p MemorySwapMax=0 uv run python <this file> RUN NAMES
"""
import sys

import gcrl  # noqa: F401

from gcrl import checks, graph, runs

RUN = sys.argv[1]
NAMES = sys.argv[2].split(",")
original = graph._confirmed
settings = {  # reach, confirm ends, confirmed edges, onward
    "v1-like": (1, False, False, 24),
    "ends": (1, True, False, 24),
    "edges": (1, False, True, 24),
    "reach3": (3, False, False, 24),
    "onward32": (1, False, False, 32),
}
root = runs.repository(runs.working_tree())
for name in NAMES:
    reach, ends, edges, onward = settings[name]
    graph.CELL_REACH, graph.CELL_CONFIRM_ENDS, graph.CELL_ONWARD = reach, ends, onward
    graph._confirmed = original if edges else (lambda keys, marks, between, matrix, confirm, hashed: matrix)
    found = checks.rescore(root, RUN, {"cells": {"graph_cells": 0.5, "graph_cells_routes": "cells"}})
    rows = next(iter(found.values()))["cells"]
    print(f"{name}: J {rows[0]['J']:.3f} J^record {rows[0]['J^record']:.3f} cycling {rows[0].get('cycling')}", flush=True)
