"""How common are long stalls (the agent standing still, moving under 0.05 units, for 100 steps or more in a row)
in recent runs' stored experience; for each: run, layout, seed, first step, length and place."""
import json
import sys
from pathlib import Path

import numpy as np

from gcrl import runs

ROOT = Path("/home/cboost/Cboost/Experiments/multivariate-gaussian-interpolation")
for run in sys.argv[1:]:
    try:
        found = runs.experience(ROOT, run)
    except SystemExit:
        continue
    manifest = json.load(open(ROOT / "runs" / run / "manifest.json"))
    for member in range(found["position"].shape[0]):
        pos = found["position"][member, :, 0]
        still = np.linalg.norm(np.diff(pos[:, :2], axis=0), axis=1) < 0.05
        stalls, start = [], None
        for t, s in enumerate(still):
            if s and start is None:
                start = t
            if not s and start is not None:
                if t - start >= 100:
                    stalls.append((start, t - start, pos[start, :2].round(1).tolist()))
                start = None
        if stalls:
            print(run, manifest["layout"], manifest["settings"].get("variant"), "member", member, stalls)
