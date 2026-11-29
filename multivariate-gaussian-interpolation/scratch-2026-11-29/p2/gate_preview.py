"""Gate preview on layouts 01-03 from stored runs: per layout and seed the first evaluation with J^record <= 0.021 and
the J^record curve; the mean over layouts (each seed's curve held at its last evaluation between its own evaluations,
a 4,000-step run held from 4,000 on) at the steps of the 12,000-step grid, and its first step at or below 0.021."""
import json, sys
import numpy as np
root = "/home/cboost/Cboost/Experiments/multivariate-gaussian-interpolation/runs/"
sets = {"a": {"layout-01": "20261129-040728-base-01-s012", "layout-02": "20261129-041140-base-02-s012",
              "layout-03": "20261129-040617-base4-03"},
        "b": {"layout-01": ["20261129-091435-joined-cleanup4-01-to-12000", "20261129-091723-joined-cleanup-01-s12"],
              "layout-02": ["20261129-091500-joined-cleanup4-02-to-12000", "20261129-091951-joined-cleanup-02-s12"],
              "layout-03": ["20261129-040352-joined-cleanup4-03", "20261129-091723-joined-cleanup-03-s345"]}}
LEVEL = 0.021
grid = [250, 435, 756, 1314, 2284, 3970, 6902, 8300, 12000]
for name, runs in sets.items():
    print(f"set {name}")
    curves = {}
    for layout, listed in runs.items():
        held_values = []
        for run in ([listed] if isinstance(listed, str) else listed):
            rows = [json.loads(l) for l in open(root + run + "/events.jsonl") if '"step"' in l]
            steps = np.array([r["step"] for r in rows])
            jr = np.array([r["shortfall_on_record"] for r in rows])  # (evaluations, members)
            for m in range(jr.shape[1]):
                first = steps[np.argmax(jr[:, m] <= LEVEL)] if np.any(jr[:, m] <= LEVEL) else None
                print(f"  {layout} {run[16:]} member {m}: first J^record <= {LEVEL} at {first}; at the end {jr[-1, m]:.3f}")
                held_values.append([jr[np.searchsorted(steps, t, side="right") - 1, m] for t in grid])
        curves[layout] = list(np.mean(held_values, axis=0))
    mean = np.mean([curves[l] for l in curves], axis=0)
    first = next((t for t, v in zip(grid, mean) if v <= LEVEL), None)
    print("  mean over layouts (each layout's mean over its seeds): " + ", ".join(f"{t} {v:.3f}" for t, v in zip(grid, mean)))
    print(f"  first grid step with the mean <= {LEVEL}: {first}")
