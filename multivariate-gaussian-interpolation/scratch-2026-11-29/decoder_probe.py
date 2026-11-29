"""Decoder probe: can the position be read back from `embedded-noisy` observations by a model that knows neither the
number of hidden dimensions nor the maze?

Bed: layout-02, `embedded-noisy` (16 features of tanh(A [position, 4 noise] + b)), step 0.5, resets every 100 steps.
Data: random play (actions uniform in the unit disc), 64 environments x 3000 steps; the true position and noise are
kept for scoring only. The last fifth of each environment's steps is held out.

Decoders, each trained on (obs_t, a_t, obs_t+1) only:
  aligned      MLP obs -> 2, loss Huber(h(o') - h(o) - a): the decoded move should equal the action (walls unseen,
               so blocked steps are outliers). Output in steps.
  contrastive  MLP obs -> 8 latents and a forward model f(z, a); InfoNCE picks z' among the batch by -|z' - f(z, a)|^2.
               Nothing tells it the hidden state has 2 dimensions.
Scored against: a supervised MLP obs -> position (the same network's floor), and the raw features.
Measures: position error in steps after the best similarity map (Procrustes with scale) for `aligned`, after the best
MLP readout for `contrastive`; noise R^2 from each code (0 = noise dropped); TwoNN intrinsic dimension of raw obs and
of the contrastive code (expect about 6 and 2).
Run from the repository: uv run python <this file> [VARIANT] [--old-scale]
  VARIANT       default embedded-noisy; e.g. embedded-blob+embedded-noisy
  --old-scale   the curved map before its 1/sqrt(inputs) scaling (entries of deviation 1), for comparison
"""
import sys

import jax
import jax.numpy as jnp
import numpy as np
import optax

from gcrl import difficulties
from gcrl.environment import maze

LAYOUT, STEP, MAX_STEPS = "layout-02", 0.5, 100
VARIANT = next((a for a in sys.argv[1:] if not a.startswith("--")), "embedded-noisy")
if "--old-scale" in sys.argv:
    def _old_curved_map(dimensions, size, seed=difficulties.EMBEDDING_SEED + 1):
        rng = np.random.default_rng(seed)
        return difficulties.CURVATURE * rng.normal(size=(size, dimensions)), rng.uniform(-0.5, 0.5, size=size)
    difficulties.curved_map = _old_curved_map
ENVS, STEPS, LATENT = 64, 3000, 8


def collect(seed=0):
    env = maze(LAYOUT, STEP, MAX_STEPS, VARIANT)
    keys = jax.random.split(jax.random.PRNGKey(seed), ENVS)
    obs0, state0 = jax.vmap(env.reset)(keys)

    def one(carry, key):
        obs, state = carry
        k_act, k_step = jax.random.split(key)
        r = jnp.sqrt(jax.random.uniform(k_act, (ENVS,)))
        angle = jax.random.uniform(jax.random.fold_in(k_act, 1), (ENVS,), maxval=2 * jnp.pi)
        action = jnp.stack([r * jnp.cos(angle), r * jnp.sin(angle)], -1)
        nobs, nstate, was_reset = jax.vmap(env.step)(jax.random.split(k_step, ENVS), state, action)
        out = dict(obs=obs, action=action, next_obs=nobs, reset=was_reset, position=state.inner.position,
                   next_position=nstate.inner.position, noise=state.noise)
        return (nobs, nstate), out

    _, data = jax.lax.scan(one, (obs0, state0), jax.random.split(jax.random.PRNGKey(seed + 1), STEPS))
    data = {k: np.asarray(v).swapaxes(0, 1) for k, v in data.items()}   # (envs, steps, ...)
    cut = int(0.8 * STEPS)
    split = lambda part: {k: v[:, part].reshape(-1, *v.shape[2:]) for k, v in data.items()}
    train, test = split(slice(0, cut)), split(slice(cut, None))
    keep = lambda d: {k: v[~d["reset"]] for k, v in d.items()}
    return keep(train), keep(test)


def mlp_init(key, sizes):
    keys = jax.random.split(key, len(sizes))
    return [(jax.random.normal(k, (a, b)) * jnp.sqrt(2.0 / a), jnp.zeros(b)) for k, a, b in zip(keys, sizes, sizes[1:])]


def mlp(p, x):
    for w, b in p[:-1]:
        x = jax.nn.gelu(x @ w + b)
    return x @ p[-1][0] + p[-1][1]


def train(params, loss_fn, data, steps=8000, batch=512, lr=1e-3, seed=0):
    opt = optax.adam(optax.cosine_decay_schedule(lr, steps))
    state = opt.init(params)
    n = len(next(iter(data.values())))
    arrays = {k: jnp.asarray(v) for k, v in data.items()}

    @jax.jit
    def update(p, s, k):
        i = jax.random.randint(k, (batch,), 0, n)
        loss, g = jax.value_and_grad(loss_fn)(p, {key: v[i] for key, v in arrays.items()})
        u, s = opt.update(g, s, p)
        return optax.apply_updates(p, u), s, loss

    key = jax.random.PRNGKey(seed)
    for t in range(steps):
        key, k = jax.random.split(key)
        params, state, loss = update(params, state, k)
        if t % 2000 == 0 or t == steps - 1:
            print(f"    step {t:5d} loss {float(loss):.4f}", flush=True)
    return params


def clip(a):
    return a / jnp.maximum(1.0, jnp.linalg.norm(a, axis=-1, keepdims=True))


def procrustes_error(pred, true):
    """Mean distance after the best rotation/reflection, scale and shift taking pred onto true; and that scale."""
    mp, mt = pred.mean(0), true.mean(0)
    P, T = pred - mp, true - mt
    u, s, vt = np.linalg.svd(P.T @ T)
    R = u @ vt
    scale = s.sum() / (P ** 2).sum()
    return np.linalg.norm(scale * P @ R - T, axis=-1).mean(), scale


def r2(pred, true):
    return 1 - ((pred - true) ** 2).sum() / ((true - true.mean(0)) ** 2).sum()


def readout(code_train, target_train, code_test, target_test, seed=0):
    """Held-out R^2 and mean error of an MLP from a code to a target."""
    mu, sd = code_train.mean(0), code_train.std(0) + 1e-6
    data = dict(x=(code_train - mu) / sd, y=target_train)
    p = mlp_init(jax.random.PRNGKey(seed), [code_train.shape[1], 256, 256, target_train.shape[1]])
    p = train(p, lambda q, d: jnp.mean((mlp(q, d["x"]) - d["y"]) ** 2), data, steps=4000, seed=seed)
    pred = np.asarray(mlp(p, jnp.asarray((code_test - mu) / sd)))
    return r2(pred, target_test), np.linalg.norm(pred - target_test, axis=-1).mean()


def two_nn(x, n=4000, seed=0):
    x = x[np.random.default_rng(seed).choice(len(x), n, replace=False)]
    d = np.sqrt(((x[:, None] - x[None]) ** 2).sum(-1))
    np.fill_diagonal(d, np.inf)
    r = np.sort(d, axis=1)[:, :2]
    mu = r[:, 1] / r[:, 0]
    return n / np.log(mu).sum()


def main():
    tr, te = collect()
    pos_tr, pos_te = tr["position"] / STEP, te["position"] / STEP       # in steps
    print(f"variant {VARIANT}, {'old' if '--old-scale' in sys.argv else 'new'} scale; features within 1e-3 of "
          f"+-1: {np.mean(np.abs(tr['obs']) > 1 - 1e-3):.3f}")
    print(f"transitions: train {len(tr['obs'])}, test {len(te['obs'])}; maze spans "
          f"{np.ptp(pos_tr, 0).round(1)} steps", flush=True)

    print("supervised obs -> position (floor of this network):", flush=True)
    sup_r2, sup_err = readout(tr["obs"], pos_tr, te["obs"], pos_te)

    print("aligned decoder:", flush=True)
    huber = lambda x: jnp.where(jnp.abs(x) < 0.1, 0.5 * x ** 2, 0.1 * (jnp.abs(x) - 0.05))
    h = mlp_init(jax.random.PRNGKey(1), [tr["obs"].shape[1], 256, 256, 2])
    h = train(h, lambda p, d: jnp.mean(huber(mlp(p, d["next_obs"]) - mlp(p, d["obs"]) - clip(d["action"]))), tr)
    aligned_te = np.asarray(mlp(h, jnp.asarray(te["obs"])))
    aligned_err, aligned_scale = procrustes_error(aligned_te, pos_te)
    aligned_tr = np.asarray(mlp(h, jnp.asarray(tr["obs"])))
    print("  noise readout from the aligned code:", flush=True)
    aligned_noise_r2, _ = readout(aligned_tr, tr["noise"], aligned_te, te["noise"])

    print("contrastive code:", flush=True)
    keys = jax.random.split(jax.random.PRNGKey(2))
    params = dict(enc=mlp_init(keys[0], [tr["obs"].shape[1], 256, 256, LATENT]), fwd=mlp_init(keys[1], [LATENT + 2, 256, LATENT]))

    def nce(p, d):
        z, z_next = mlp(p["enc"], d["obs"]), mlp(p["enc"], d["next_obs"])
        guess = z + mlp(p["fwd"], jnp.concatenate([z, clip(d["action"])], -1))
        logits = -((guess[:, None] - z_next[None]) ** 2).sum(-1)
        return -jnp.mean(jax.nn.log_softmax(logits, axis=1).diagonal())

    params = train(params, nce, tr, steps=10000)
    z_tr, z_te = (np.asarray(mlp(params["enc"], jnp.asarray(d["obs"]))) for d in (tr, te))
    print("  position and noise readouts from the contrastive code:", flush=True)
    con_r2, con_err = readout(z_tr, pos_tr, z_te, pos_te)
    con_noise_r2, _ = readout(z_tr, tr["noise"], z_te, te["noise"])
    sv = np.linalg.svd(z_te - z_te.mean(0), compute_uv=False) ** 2
    print("  raw-feature noise readout:", flush=True)
    raw_noise_r2, _ = readout(tr["obs"], tr["noise"], te["obs"], te["noise"])

    print("\nRESULTS (held out; errors in steps of 0.5)")
    print(f"  supervised obs->position     R2 {sup_r2:.4f}  error {sup_err:.3f}")
    print(f"  aligned decoder (no labels)  error {aligned_err:.3f} after similarity fit, fitted scale {aligned_scale:.3f}"
          f" (1 = decoded steps are true steps); noise R2 from it {aligned_noise_r2:.3f}")
    print(f"  contrastive code (8 latents) position R2 {con_r2:.4f} error {con_err:.3f}; noise R2 from it "
          f"{con_noise_r2:.3f} (raw features: {raw_noise_r2:.3f})")
    print(f"  contrastive variance share by component {np.round(sv / sv.sum(), 3)}")
    print(f"  TwoNN intrinsic dimension: raw obs {two_nn(te['obs']):.2f}, contrastive code {two_nn(z_te):.2f}, "
          f"aligned code {two_nn(aligned_te):.2f}, true position {two_nn(pos_te):.2f}")


if __name__ == "__main__":
    main()
