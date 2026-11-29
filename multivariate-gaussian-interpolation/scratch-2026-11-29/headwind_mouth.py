"""Card I6's check: near the headwind corridor's mouth, does the inward direction count as tried?

For each step taken inside the corridor or within half a step of its mouth: the action, how far it moved, and
whether a kept step taken earlier within half a step (0.25 units) of where this one starts went inward (sector 0
of 8, as `collection.sector`) - the count early tries and excursions read (`collection.local_tries`)."""
from pathlib import Path

import numpy as np

from gcrl import runs

ROOT = Path("/home/cboost/Cboost/Experiments/multivariate-gaussian-interpolation")
RUN = "20261128-141733-worlds-headwind"
found = runs.experience(ROOT, RUN)
print({name: value.shape for name, value in found.items()})

ROOM, LOW, HIGH, REACH = 6.0, 2.5, 3.5, 0.25


def sector(action, sectors=8):
    angle = np.mod(np.arctan2(action[..., 1], action[..., 0]), 2 * np.pi)
    return np.minimum((angle / (2 * np.pi) * sectors).astype(int), sectors - 1)


for member in range(found["position"].shape[0]):
    position, action = found["position"][member, :, 0], found["action"][member, :, 0]
    after = np.roll(position, -1, axis=0)
    moved = after - position
    near = (position[:, 0] > ROOM - REACH) & (position[:, 1] > LOW) & (position[:, 1] < HIGH)
    inward = (sector(action) == 0) | (sector(action) == 7)  # within 45 degrees of +x
    depth = np.maximum(position[:, 0] - ROOM, 0)
    steps = np.flatnonzero(near[:-1])
    tried_before = []
    for t in steps:
        close = np.linalg.norm(position[:t] - position[t], axis=-1) <= REACH
        tried_before.append(bool(np.any(close & inward[:t])))
    tried_before = np.asarray(tried_before)
    print(f"member {member}: {len(steps)} steps near the mouth or inside; deepest {depth.max():.2f} of 6")
    print(f"  inward actions there {inward[steps].mean():.2f}; their x progress mean {moved[steps][inward[steps], 0].mean():.3f}")
    print(f"  inward already tried within {REACH} of the start: {tried_before.mean():.2f}")
    for lo, hi in ((0, 0.1), (0.1, 0.5), (0.5, 6)):
        sel = steps[(depth[steps] >= lo) & (depth[steps] < hi)]
        if len(sel):
            print(f"  depth {lo}-{hi}: {len(sel)} steps, inward {inward[sel].mean():.2f}, x progress {moved[sel, 0].mean():.3f}")
