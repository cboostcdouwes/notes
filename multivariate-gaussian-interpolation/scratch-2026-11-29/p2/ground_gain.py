"""Ground tries' uncounted steps in a run's experience (member 0): how far they moved forward along their action, in
steps, and how far they ended from their aim; the closing form, replayed on the recorded stream."""
import sys
import numpy as np
from gcrl import runs
from gcrl.collection import EARLY_REACH, GROUND_TOLERANCE

run, step_length = sys.argv[1], 0.5
seen = runs.experience(runs.repository(runs.working_tree()), run)
pos = seen["position"][0, :, 0, :2].astype(np.float64)
act = seen["action"][0, :, 0, :2].astype(np.float64)
n = min(len(pos) - 1, 4000)
reach, tol = EARLY_REACH * step_length, GROUND_TOLERANCE * step_length
sec = lambda a: (np.mod(np.arctan2(a[..., 1], a[..., 0]), 2 * np.pi) / (2 * np.pi) * 8).astype(int).clip(0, 7)
fruitful = np.zeros(n, bool)
gain = np.zeros(n)
for t in range(n):
    way = act[t] / max(np.linalg.norm(act[t]), 1e-12)
    gain[t] = (pos[t + 1] - pos[t]) @ way / step_length
    short = np.linalg.norm(pos[t] + step_length * act[t] - pos[t + 1]) >= reach
    offsets = pos[:t + 1] - pos[t + 1]
    blocking = (np.linalg.norm(offsets, axis=1) < reach) & (offsets @ way >= -tol)
    fruitful[t] = gain[t] * step_length > tol and short and not blocking.any()
    if not fruitful[t] and t > 0:
        hit = fruitful[:t] & (sec(act[:t]) == sec(act[t])) & (np.linalg.norm(pos[1:t + 1] - pos[t], axis=1) < reach)
        fruitful[:t][hit] = False
g = gain[:n][fruitful]
print(run, f"uncounted at the end {fruitful.mean():.3f} of {n}; their forward gain in steps: quartiles "
      f"{np.percentile(g, [25, 50, 75]).round(2) if len(g) else []}; share under 0.4 {np.mean(g < 0.4):.2f}")
