"""Decoder probe with embedded actions: can a display be read back from the observations when the actions, too,
reach the world through an unknown map, and the decoder knows neither the hidden dimensions, the action map nor the
maze?

Bed: layout-02, step 0.5, resets every 100 steps, a VARIANT ending in `curved-actions` (4-D actions through a fixed
random smooth map onto the world's 2-D move). The curved map is the one scaled by 1/sqrt(inputs).
Data: random play (actions uniform in the 4-D unit ball), 64 environments x 3000 steps; the true position and noise
are kept for scoring only. The last fifth of each environment's steps is held out.

Decoder (flat controls), trained on (obs_t, a_t, obs_t+1) only: an encoder h: obs -> 8 latents and an action net
g: action -> 8 latents; InfoNCE picks h(o') among the batch by -|h(o') - h(o) - g(a)|^2. Its one assumption: an action
moves the hidden state the same way wherever it is (false only at walls). Under it the code is the position up to an
affine map. The display is the code's two leading principal components.
Scored against: a supervised MLP obs -> position (the network's floor) and the generic contrastive code of
`decoder_probe.py` (forward model f(z, a), which has no such assumption).
Measures (held out, in steps of 0.5): display error after the best affine map and after the best similarity map (the
gap is the shear a player would see); MLP-readout error from each 8-latent code; noise R^2 from the display;
variance share of the code's components (how many dimensions it found).
Run from the repository: uv run python <this file> VARIANT
"""
import sys

import jax
import jax.numpy as jnp
import numpy as np

from decoder_probe import mlp, mlp_init, procrustes_error, r2, readout, train
from gcrl.environment import maze

LAYOUT, STEP, MAX_STEPS = "layout-02", 0.5, 100
VARIANT = sys.argv[1]
ENVS, STEPS, LATENT = 64, 3000, 8


def collect(seed=0):
    env = maze(LAYOUT, STEP, MAX_STEPS, VARIANT)
    dims = env.action_dimensions
    obs0, state0 = jax.vmap(env.reset)(jax.random.split(jax.random.PRNGKey(seed), ENVS))

    def one(carry, key):
        obs, state = carry
        k_dir, k_len, k_step = jax.random.split(key, 3)
        direction = jax.random.normal(k_dir, (ENVS, dims))
        direction /= jnp.linalg.norm(direction, axis=-1, keepdims=True)
        action = direction * jax.random.uniform(k_len, (ENVS, 1)) ** (1 / dims)
        nobs, nstate, was_reset = jax.vmap(env.step)(jax.random.split(k_step, ENVS), state, action)
        return (nobs, nstate), dict(obs=obs, action=action, next_obs=nobs, reset=was_reset,
                                    position=state.inner.position, noise=state.noise)

    _, data = jax.lax.scan(one, (obs0, state0), jax.random.split(jax.random.PRNGKey(seed + 1), STEPS))
    data = {k: np.asarray(v).swapaxes(0, 1) for k, v in data.items()}
    cut = int(0.8 * STEPS)
    split = lambda part: {k: v[:, part].reshape(-1, *v.shape[2:]) for k, v in data.items()}
    keep = lambda d: {k: v[~d["reset"]] for k, v in d.items()}
    return keep(split(slice(0, cut))), keep(split(slice(cut, None))), dims


def affine_error(pred, true):
    x = np.concatenate([pred, np.ones((len(pred), 1))], 1)
    w, *_ = np.linalg.lstsq(x, true, rcond=None)
    return np.linalg.norm(x @ w - true, axis=-1).mean()


def nce(guess, z_next):
    logits = -((guess[:, None] - z_next[None]) ** 2).sum(-1)
    return -jnp.mean(jax.nn.log_softmax(logits, axis=1).diagonal())


def main():
    tr, te, dims = collect()
    obs_dims = tr["obs"].shape[1]
    pos_tr, pos_te = tr["position"] / STEP, te["position"] / STEP
    print(f"variant {VARIANT}: obs {obs_dims}-D, action {dims}-D; transitions train {len(tr['obs'])}, "
          f"test {len(te['obs'])}; features within 1e-3 of +-1: {np.mean(np.abs(tr['obs']) > 1 - 1e-3):.3f}", flush=True)

    print("supervised obs -> position:", flush=True)
    sup_r2, sup_err = readout(tr["obs"], pos_tr, te["obs"], pos_te)

    print("flat-controls decoder:", flush=True)
    keys = jax.random.split(jax.random.PRNGKey(3))
    flat = dict(enc=mlp_init(keys[0], [obs_dims, 256, 256, LATENT]), act=mlp_init(keys[1], [dims, 128, 128, LATENT]))
    flat = train(flat, lambda p, d: nce(mlp(p["enc"], d["obs"]) + mlp(p["act"], d["action"]),
                                        mlp(p["enc"], d["next_obs"])), tr, steps=10000)
    z_tr, z_te = (np.asarray(mlp(flat["enc"], jnp.asarray(d["obs"]))) for d in (tr, te))
    centre = z_tr.mean(0)
    _, sv, vt = np.linalg.svd(z_tr - centre, full_matrices=False)
    shown_tr, shown_te = (z_tr - centre) @ vt[:2].T, (z_te - centre) @ vt[:2].T
    flat_affine, flat_similar = affine_error(shown_te, pos_te), procrustes_error(shown_te, pos_te)[0]
    print("  readouts from the flat code:", flush=True)
    flat_r2, flat_err = readout(z_tr, pos_tr, z_te, pos_te)
    noise_r2, _ = readout(shown_tr, tr["noise"], shown_te, te["noise"])

    print("generic contrastive code:", flush=True)
    keys = jax.random.split(jax.random.PRNGKey(2))
    gen = dict(enc=mlp_init(keys[0], [obs_dims, 256, 256, LATENT]), fwd=mlp_init(keys[1], [LATENT + dims, 256, LATENT]))

    def generic(p, d):
        z = mlp(p["enc"], d["obs"])
        return nce(z + mlp(p["fwd"], jnp.concatenate([z, d["action"]], -1)), mlp(p["enc"], d["next_obs"]))

    gen = train(gen, generic, tr, steps=10000)
    g_tr, g_te = (np.asarray(mlp(gen["enc"], jnp.asarray(d["obs"]))) for d in (tr, te))
    gen_r2, gen_err = readout(g_tr, pos_tr, g_te, pos_te)
    gsv = np.linalg.svd(g_te - g_te.mean(0), compute_uv=False) ** 2

    share = sv ** 2 / (sv ** 2).sum()
    print("\nRESULTS (held out; errors in steps of 0.5)")
    print(f"  supervised obs->position       R2 {sup_r2:.4f}  error {sup_err:.3f}")
    print(f"  flat-controls display (2 PCs)  error {flat_affine:.3f} after affine map, {flat_similar:.3f} after "
          f"similarity map; noise R2 from it {noise_r2:.3f}")
    print(f"  flat-controls code (8)         readout R2 {flat_r2:.4f} error {flat_err:.3f}; variance share "
          f"{np.round(share, 3)}")
    print(f"  generic contrastive code (8)   readout R2 {gen_r2:.4f} error {gen_err:.3f}; variance share "
          f"{np.round(gsv / gsv.sum(), 3)}")


if __name__ == "__main__":
    main()
