"""Decoder probe, black box: a predictive code made simple by its local rank, the number of directions it varies in
around each state, rather than by its information.

Bed: layout-02, step 0.5, resets every 100 steps, `embedded-blob+embedded-noisy+curved-actions` (16 features, 4-D
actions through an unknown map), curved map scaled by 1/sqrt(inputs). Data: random play as `decoder_probe_actions.py`
(64 environments x 3000 steps, last fifth held out); true position and noise used for scoring only.

Nothing about the environment is assumed. Encoder h: obs -> LATENT; forward model f(z, a), any function; InfoNCE must
pick h(o') among 512 by -|h(o') - h(o) - f(h(o), a)|^2 / T (keep what predicts). Simplicity: of 2048 codes in a
batch, the first 256 are anchors; each anchor's NEAR nearest codes (chosen without gradient) give a local matrix D
of displacements from their mean; LAMBDA * ||D||_* / ||D||_F is paid (1 for one direction, sqrt(r) for r equal
directions; scale-free). A surface curled through many coordinates still has low local rank, so this flattens the
code's use of dimensions locally without asking it to lose information.
Display: the code's two leading principal components, and Laplacian eigenmaps (`decoder_ib.eigenmap`) as before.
Measures (held out, steps of 0.5): local dimension (components holding 90% of each 10-neighbour patch's variance,
mean, and the mean patch spectrum); global variance share; position readout (MLP, labels) and noise R^2 from the
code; for each screen, neighbour agreement (share of the 10 nearest true neighbours also nearest on screen; random
about 0.003) and error after the best affine map.
Run from the repository: uv run python <this file> embedded-blob+embedded-noisy+curved-actions [LAMBDA ...]
"""
import sys

import jax
import jax.numpy as jnp
import numpy as np

from decoder_ib import eigenmap, neighbour_agreement
from decoder_probe import mlp, mlp_init, readout, train
from decoder_probe_actions import affine_error, collect

LATENT, NEAR, ANCHORS, CONTRAST, SHOWN, STEP_UNIT = 8, 8, 256, 512, 3000, 0.5
LAMBDAS = [float(x) for x in sys.argv[2:]] or [0.0, 0.3, 1.0, 3.0]


def local_ratio(codes):
    anchors = codes[:ANCHORS]
    d2 = jax.lax.stop_gradient(((anchors[:, None] - codes[None]) ** 2).sum(-1))
    _, near = jax.lax.top_k(-d2, NEAR + 1)                        # the anchor itself and its NEAR nearest
    patch = codes[near]                                           # (ANCHORS, NEAR + 1, LATENT)
    patch = patch - patch.mean(1, keepdims=True)
    s = jnp.linalg.svd(patch, compute_uv=False)
    return jnp.mean(s.sum(-1) / jnp.sqrt((s ** 2).sum(-1) + 1e-12))


def fit(tr, dims, lam, seed=0, return_params=False):
    obs_dims = tr["obs"].shape[1]
    keys = jax.random.split(jax.random.PRNGKey(seed), 2)
    params = dict(enc=mlp_init(keys[0], [obs_dims, 256, 256, LATENT]),
                  fwd=mlp_init(keys[1], [LATENT + dims, 256, 256, LATENT]), log_t=jnp.zeros(()))

    def loss(p, d):
        z = mlp(p["enc"], d["obs"])
        guess = z[:CONTRAST] + mlp(p["fwd"], jnp.concatenate([z[:CONTRAST], d["action"][:CONTRAST]], -1))
        target = mlp(p["enc"], d["next_obs"][:CONTRAST])
        logits = -((guess[:, None] - target[None]) ** 2).sum(-1) * jnp.exp(-p["log_t"])
        nce = -jnp.mean(jax.nn.log_softmax(logits, axis=1).diagonal())
        return nce + lam * local_ratio(z)

    params = train(params, loss, tr, steps=15000, batch=2048)
    if return_params:
        return params
    return lambda o: np.asarray(mlp(params["enc"], jnp.asarray(o)))


def local_dimension(code, k=10, keep=0.9):
    d2 = ((code[:, None] - code[None]) ** 2).sum(-1)
    near = np.argsort(d2, axis=1)[:, :k + 1]
    patch = code[near] - code[near].mean(1, keepdims=True)
    var = np.linalg.svd(patch, compute_uv=False) ** 2
    share = var / var.sum(-1, keepdims=True)
    count = (np.cumsum(share, -1) < keep).sum(-1) + 1
    return count.mean(), share.mean(0)


def main():
    tr, te, dims = collect()
    pos_tr, pos_te = tr["position"] / STEP_UNIT, te["position"] / STEP_UNIT
    pick = np.random.default_rng(1).choice(len(te["obs"]), SHOWN, replace=False)
    true = pos_te[pick]
    lines = []
    for lam in LAMBDAS:
        print(f"lambda {lam}:", flush=True)
        encode = fit(tr, dims, lam)
        z_tr, z_te = encode(tr["obs"]), encode(te["obs"])
        pos_r2, pos_err = readout(z_tr, pos_tr, z_te, pos_te)
        noise_r2, _ = readout(z_tr, tr["noise"], z_te, te["noise"])
        code = z_te[pick]
        local, spectrum = local_dimension(code)
        centred = code - code.mean(0)
        _, sv, vt = np.linalg.svd(centred, full_matrices=False)
        pcs = centred @ vt[:2].T
        vectors, values, found = eigenmap(code)
        lines += [f"  lambda {lam}: local dimension {local:.2f}, patch spectrum {np.round(spectrum, 3)}; global share "
                  f"{np.round(sv ** 2 / (sv ** 2).sum(), 3)}",
                  f"    position readout R2 {pos_r2:.4f} error {pos_err:.3f}; noise R2 {noise_r2:.3f}",
                  f"    8-D code: neighbours {neighbour_agreement(code, true):.3f}",
                  f"    2 PCs as screen: neighbours {neighbour_agreement(pcs, true):.3f}, affine error "
                  f"{affine_error(pcs, true):.3f}",
                  f"    eigenmap ({found} dims by gap): first two neighbours {neighbour_agreement(vectors[:, :2], true):.3f}"
                  f", affine error {affine_error(vectors[:, :2], true):.3f}"]
        print("\n".join(lines[-5:]), flush=True)
    print("\nRESULTS (held out; errors in steps of 0.5)\n" + "\n".join(lines))


if __name__ == "__main__":
    main()
