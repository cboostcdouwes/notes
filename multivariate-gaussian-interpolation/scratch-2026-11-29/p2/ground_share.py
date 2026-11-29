"""Which kept steps ground tries leave uncounted in a run's experience: the share, by stretch of steps, and how many
of them ended where the next step in the same sector moved nothing forward (a wall)."""
import sys
import numpy as np
from gcrl import runs
from gcrl.collection import EARLY_REACH, GROUND_TOLERANCE

run, step_length = sys.argv[1], 0.5
root = runs.repository(runs.working_tree())
seen = runs.experience(root, run)
pos = seen["position"][0, :, 0, :2].astype(np.float64)
act = seen["action"][0, :, 0, :2].astype(np.float64)
n = len(pos) - 1
reach, tol = EARLY_REACH * step_length, GROUND_TOLERANCE * step_length
fruitful = np.zeros(n, bool)
for t in range(n):
    move = act[t]
    way = move / max(np.linalg.norm(move), 1e-12)
    forward = (pos[t + 1] - pos[t]) @ way > tol
    short = np.linalg.norm(pos[t] + step_length * move - pos[t + 1]) >= reach
    offsets = pos[:t + 1] - pos[t + 1]
    blocking = (np.linalg.norm(offsets, axis=1) < reach) & (offsets @ way >= -tol)
    fruitful[t] = forward and short and not blocking.any()
    if not fruitful[t] and t > 0:  # closing: uncounted steps of this sector that ended within reach of where this began
        sec = lambda a: (np.mod(np.arctan2(a[..., 1], a[..., 0]), 2 * np.pi) / (2 * np.pi) * 8).astype(int).clip(0, 7)
        ends = pos[1:t + 1]
        hit = fruitful[:t] & (sec(act[:t]) == sec(act[t])) & (np.linalg.norm(ends - pos[t], axis=1) < reach)
        fruitful[:t][hit] = False
for a, b in [(0, 250), (250, 1000), (1000, 2000), (2000, n)]:
    print(f"steps {a}-{b}: uncounted {fruitful[a:b].mean():.3f}")
print("x of uncounted steps' ends > 6 (headwind corridor):", np.mean(pos[1:][fruitful][:, 0] > 6).round(3), "count", fruitful.sum())
