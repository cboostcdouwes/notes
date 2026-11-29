"""From the stored evaluation runs (the first 25 per seed) at the last evaluation: the share of runs whose car comes
within a tolerance of the goal's pose (position on the torus and heading) at some step, and the first such step."""
from pathlib import Path
import numpy as np
from gcrl import runs, car

ROOT = Path("/home/cboost/Cboost/Experiments/multivariate-gaussian-interpolation")
TOLERANCES = ((0.5, 0.5), (0.25, 0.25))  # units, radians
for label in ("worlds-dubins", "dubins-near-goal", "dubins-every-step", "dubins-long", "worlds-reeds-shepp"):
    record = next(r for r in runs.records(ROOT) if r["label"] == label)
    file = sorted((runs.tier_folder(ROOT, "large", record["id"]) / "evaluations").glob("*.npz"))[-1]
    with np.load(file) as shown:
        obs, goal = shown["observations"], shown["goal"]  # (members, runs, steps, 6), (members, runs, 6)
    angle = lambda o, c, s: np.arctan2(o[..., s], o[..., c])
    position = np.stack([angle(obs, 0, 1), angle(obs, 2, 3)], -1) * car.ARENA / (2 * np.pi)
    target = np.stack([angle(goal, 0, 1), angle(goal, 2, 3)], -1)[:, :, None] * car.ARENA / (2 * np.pi)
    apart = np.linalg.norm(np.mod(position - target + car.ARENA / 2, car.ARENA) - car.ARENA / 2, axis=-1)
    turned = np.abs(np.mod(angle(obs, 4, 5) - angle(goal, 4, 5)[:, :, None] + np.pi, 2 * np.pi) - np.pi)
    parts = []
    for distance, heading in TOLERANCES:
        within = (apart < distance) & (turned < heading)
        reached = within.any(axis=-1)
        parts.append(f"within {distance} / {heading} rad: {reached.mean():.2f} of runs "
                     f"(per seed {', '.join(f'{m:.2f}' for m in reached.mean(axis=1))})")
    print(f"{label:20s} at {file.stem}: " + "; ".join(parts), flush=True)
