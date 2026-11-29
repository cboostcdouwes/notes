"""Card LM (learned moved coordinates), offline: fit the change of observation per action, dO = W a, by least squares
over a run's stored steps; R^2 of that fit; then u = W+ o (the observation projected into action space) against the
true moved coordinates (the world's position), as R^2 of the best linear map from u to them.
Runs: hints withheld, the 16-coordinate embedding (linear, orthonormal), the noise maze, and a nonlinear embedding
made here (tanh of a random linear map of the position, 16 coordinates) on a plain run's positions; and the Dubins
car (pose as cos/sin coordinates)."""
import sys
from pathlib import Path

import numpy as np

from gcrl import runs
from gcrl.difficulties import embedding

ROOT = Path("/home/cboost/Cboost/Experiments/multivariate-gaussian-interpolation")


def r2(target, fitted):
    return 1 - np.sum((target - fitted) ** 2) / np.sum((target - target.mean(0)) ** 2)


def study(name, obs, acts, truth):
    keep = (np.linalg.norm(acts[:-1], axis=-1) > 0)
    d_o, a = obs[1:][keep] - obs[:-1][keep], acts[:-1][keep]
    a = a / np.maximum(1.0, np.linalg.norm(a, axis=-1, keepdims=True))
    W, *_ = np.linalg.lstsq(a, d_o, rcond=None)  # (2, D): dO ~ a W
    fit = r2(d_o, a @ W)
    u = obs @ np.linalg.pinv(W)  # (T, 2)
    design = np.concatenate([u, np.ones((len(u), 1))], 1)
    A, *_ = np.linalg.lstsq(design, truth, rcond=None)
    match = r2(truth, design @ A)
    V, *_ = np.linalg.lstsq(d_o, a, rcond=1e-3)  # (D, 2): a ~ dO V, the linear inverse model
    back = r2(a, d_o @ V)
    v = obs @ V
    design_v = np.concatenate([v, np.ones((len(v), 1))], 1)
    B, *_ = np.linalg.lstsq(design_v, truth, rcond=None)
    print(f"{name:36s} dO = W a: R^2 {fit:.3f}, W+ o vs position {match:.3f} | a = dO V: R^2 {back:.3f}, "
          f"o V vs position {r2(truth, design_v @ B):.3f}", flush=True)


def load(run):
    found = runs.experience(ROOT, run)
    return found["position"][0, :, 0].astype(np.float64), found["action"][0, :, 0].astype(np.float64)


obs, acts = load("20261129-022759-mdefault-no-hints-main-s0")
study("hints withheld (2 coordinates)", obs, acts, obs[:, :2])
obs, acts = load("20261129-022948-noise-main")
study("noise maze (position + noise)", obs, acts, obs[:, :2])
obs, acts = load("20261128-231456-embedded-now")
position = obs @ embedding(2, 16)  # the embedding is orthonormal: its transpose takes the observation back
study("embedding, 16 linear coordinates", obs, acts, position)
plain, acts = load("20261129-022759-mdefault-no-hints-main-s0")
rng = np.random.default_rng(0)
M = rng.normal(size=(2, 16)) * 0.5
for scale in (0.1, 0.3, 1.0):
    nonlinear = np.tanh((plain - 6.0) @ M * scale)
    study(f"tanh embedding, 16 coordinates, x{scale}", nonlinear, acts, plain)
obs, acts = load("20261129-000841-dubins-areas-u20")
angles = np.stack([np.arctan2(obs[:, 1], obs[:, 0]), np.arctan2(obs[:, 3], obs[:, 2])], 1)
study("Dubins car (cos/sin pose)", obs, acts, np.stack([np.cos(angles[:, 0]), np.cos(angles[:, 1])], 1))
