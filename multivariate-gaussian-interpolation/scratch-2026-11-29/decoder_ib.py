"""Decoder probe, black box: the simplest code of the observation that still predicts what follows, given the action.

Bed: layout-02, step 0.5, resets every 100 steps, `embedded-blob+embedded-noisy+curved-actions` (16 features, 4-D
actions through an unknown map), curved map scaled by 1/sqrt(inputs). Data: random play as `decoder_probe_actions.py`
(64 environments x 3000 steps, last fifth held out); true position and noise used for scoring only.

Nothing about the environment is assumed (no dimension count, control geometry or layout). Two stages:
  1. Predictive bottleneck. An encoder gives a Gaussian code q(z|o) = N(mu, sigma^2) in LATENT dimensions; a forward
     model f(z, a), any function, guesses the next code's mean; InfoNCE must pick mu(o') among the batch by
     -|mu(o') - f(z, a)|^2 / T (keep what predicts), and BETA * KL(q || N(0, 1)) is paid per dimension (simplify).
     A dimension worth less than its KL falls back to the prior: the count of dimensions still carrying more than
     ACTIVE nats is the number of dimensions found.
  2. Display: Laplacian eigenmaps of the k-nearest-neighbour graph of the held-out codes (closeness on screen =
     closeness in what predicts the future); its dimension is where the eigenvalues jump.
Measures (held out, in steps of 0.5): nats and count of active dimensions; position readout (MLP, labels) from mu;
noise R^2 from mu (0 = dropped); for the active dimensions and the eigenmap: error after the best affine map, and
neighbour agreement (share of each point's 10 nearest neighbours in true position that are also its 10 nearest on
screen; random about 0.003, a faithful screen near 1).
Run from the repository: uv run python <this file> embedded-blob+embedded-noisy+curved-actions [BETA ...]
"""
import sys

import jax
import jax.numpy as jnp
import numpy as np

from decoder_probe import mlp, mlp_init, r2, readout, train
from decoder_probe_actions import affine_error, collect

LATENT, ACTIVE, NEIGHBOURS, SHOWN = 8, 0.1, 10, 3000
BETAS = [float(b) for b in sys.argv[2:]] or [0.03, 0.1, 0.3]


def bottleneck(tr, dims, beta, seed=0):
    obs_dims = tr["obs"].shape[1]
    keys = jax.random.split(jax.random.PRNGKey(seed), 2)
    params = dict(enc=mlp_init(keys[0], [obs_dims, 256, 256, 2 * LATENT]),
                  fwd=mlp_init(keys[1], [LATENT + dims, 256, 256, LATENT]), log_t=jnp.zeros(()))

    def encode(p, o):
        out = mlp(p["enc"], o)
        return out[:, :LATENT], out[:, LATENT:] - 2.0          # mean, log deviation (starts near 0.14)

    def loss(p, d):
        mu, log_sd = encode(p, d["obs"])
        z = mu + jnp.exp(log_sd) * d["eps"]
        guess = z + mlp(p["fwd"], jnp.concatenate([z, d["action"]], -1))
        target, _ = encode(p, d["next_obs"])
        logits = -((guess[:, None] - target[None]) ** 2).sum(-1) * jnp.exp(-p["log_t"])
        nce = -jnp.mean(jax.nn.log_softmax(logits, axis=1).diagonal())
        kl = 0.5 * jnp.sum(jnp.mean(mu ** 2 + jnp.exp(2 * log_sd) - 2 * log_sd - 1, 0))
        return nce + beta * kl

    data = dict(tr, eps=np.random.default_rng(seed).normal(size=(len(tr["obs"]), LATENT)).astype(np.float32))
    params = train(params, loss, data, steps=15000)
    return lambda o: tuple(np.asarray(x) for x in encode(params, jnp.asarray(o)))


def kl_per_dimension(mu, log_sd):
    return 0.5 * np.mean(mu ** 2 + np.exp(2 * log_sd) - 2 * log_sd - 1, 0)


def neighbour_agreement(shown, true, k=NEIGHBOURS):
    near = lambda x: np.argsort(((x[:, None] - x[None]) ** 2).sum(-1), axis=1)[:, 1:k + 1]
    a, b = near(shown), near(true)
    return np.mean([len(set(x) & set(y)) / k for x, y in zip(a, b)])


def eigenmap(code, k=NEIGHBOURS, most=6):
    d2 = ((code[:, None] - code[None]) ** 2).sum(-1)
    nearest = np.argsort(d2, axis=1)[:, 1:k + 1]
    scale = np.median(d2[np.arange(len(code))[:, None], nearest])
    w = np.zeros_like(d2)
    rows = np.repeat(np.arange(len(code)), k)
    w[rows, nearest.ravel()] = np.exp(-d2[rows, nearest.ravel()] / scale)
    w = np.maximum(w, w.T)
    degree = w.sum(1)
    norm = w / np.sqrt(degree[:, None] * degree[None])
    values, vectors = np.linalg.eigh(np.eye(len(code)) - norm)
    values, vectors = values[1:most + 1], vectors[:, 1:most + 1] / np.sqrt(degree[:, None])
    gaps = np.diff(values) / values[:-1]
    found = int(np.argmax(gaps)) + 1
    return vectors, values, found


def main():
    tr, te, dims = collect()
    pos_tr, pos_te = tr["position"] / STEP_UNIT, te["position"] / STEP_UNIT
    pick = np.random.default_rng(1).choice(len(te["obs"]), SHOWN, replace=False)
    lines = []
    for beta in BETAS:
        print(f"beta {beta}:", flush=True)
        encode = bottleneck(tr, dims, beta)
        (mu_tr, sd_tr), (mu_te, sd_te) = encode(tr["obs"]), encode(te["obs"])
        kl = kl_per_dimension(mu_te, sd_te)
        active = np.argsort(-kl)[: int(np.sum(kl > ACTIVE))]
        pos_r2, pos_err = readout(mu_tr, pos_tr, mu_te, pos_te)
        noise_r2, _ = readout(mu_tr, tr["noise"], mu_te, te["noise"])
        code = mu_te[pick][:, active] if len(active) else mu_te[pick]
        vectors, values, found = eigenmap(code)
        true = pos_te[pick]
        lines += [f"  beta {beta}: KL per dimension {np.round(np.sort(kl)[::-1], 2)} -> {len(active)} active, "
                  f"{kl.sum():.1f} nats",
                  f"    position readout R2 {pos_r2:.4f} error {pos_err:.3f}; noise R2 {noise_r2:.3f}",
                  f"    active dimensions as screen: affine error {affine_error(code, true):.3f}, neighbour agreement "
                  f"{neighbour_agreement(code, true):.3f}",
                  f"    eigenmap: eigenvalues {np.round(values, 4)} -> {found} dimensions; first two as screen: affine "
                  f"error {affine_error(vectors[:, :2], true):.3f}, neighbour agreement "
                  f"{neighbour_agreement(vectors[:, :2], true):.3f}"]
        print("\n".join(lines[-4:]), flush=True)
    print("\nRESULTS (held out; errors in steps of 0.5)\n" + "\n".join(lines))


STEP_UNIT = 0.5

if __name__ == "__main__":
    main()
