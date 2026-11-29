"""Card I3, offline check: does the next observation of the delay run depend on the actions before the last?

Fits two small MLPs to the stored experience of run 20261128-195410-later-delay (layout-01, `--variant delay`,
both members, no resets): the step obs[t+1] - obs[t] from (obs[t], a[t]) and from (obs[t], a[t], a[t-1], a[t-2]).
Errors are mean Euclidean distances on held-out steps (the last fifth of each member), in units of a step (0.5).
Run from the repository: uv run python <this file>.
"""
from pathlib import Path

import jax
import jax.numpy as jnp
import numpy as np
import optax

RUN = "20261128-195410-later-delay"
FOLDER = Path.home() / ".cache/multivariate-gaussian-interpolation/runs/experience" / RUN
STEP = 0.5
HISTORY = 2


def load():
    stretches = [dict(np.load(file)) for file in sorted(FOLDER.glob("*.npz")) if not file.name.endswith(".partial.npz")]
    return {name: np.concatenate([s[name] for s in stretches], axis=1)[:, :, 0] for name in stretches[0]}


def pairs(data, with_history):
    train, test = [], []
    for member in range(data["position"].shape[0]):
        obs, act, reset = data["position"][member], data["action"][member], data["reset"][member]
        assert not reset.any(), "the run has no resets (max_steps 0)"
        act = act / np.maximum(1.0, np.linalg.norm(act, axis=-1, keepdims=True))
        t = np.arange(HISTORY, len(obs) - 1)
        parts = [obs[t] / 10.0, act[t]] + ([act[t - k] for k in range(1, HISTORY + 1)] if with_history else [])
        x, y = np.concatenate(parts, axis=-1), (obs[t + 1] - obs[t]) / STEP
        cut = int(0.8 * len(t))
        train.append((x[:cut], y[:cut])); test.append((x[cut:], y[cut:]))
    join = lambda chunks: tuple(np.concatenate(c) for c in zip(*chunks))
    return join(train), join(test)


def fit(train, test, key, steps=6000, hidden=256, batch=512):
    x, y = map(jnp.asarray, train)
    sizes = [x.shape[1], hidden, hidden, y.shape[1]]
    keys = jax.random.split(key, len(sizes))
    params = [(jax.random.normal(k, (a, b)) * jnp.sqrt(2.0 / a), jnp.zeros(b)) for k, a, b in zip(keys, sizes, sizes[1:])]

    def net(p, inp):
        for w, b in p[:-1]:
            inp = jax.nn.relu(inp @ w + b)
        return inp @ p[-1][0] + p[-1][1]

    opt = optax.adam(1e-3)
    state = opt.init(params)

    @jax.jit
    def update(p, s, k):
        i = jax.random.randint(k, (batch,), 0, x.shape[0])
        loss, g = jax.value_and_grad(lambda q: jnp.mean(jnp.sum((net(q, x[i]) - y[i]) ** 2, -1)))(p)
        u, s = opt.update(g, s)
        return optax.apply_updates(p, u), s, loss

    for k in jax.random.split(keys[-1], steps):
        params, state, _ = update(params, state, k)
    error = lambda xs, ys: float(jnp.mean(jnp.linalg.norm(net(params, jnp.asarray(xs)) - jnp.asarray(ys), axis=-1)))
    return error(*train), error(*test)


if __name__ == "__main__":
    data = load()
    print("steps per member:", data["position"].shape[1])
    for name, with_history in (("(obs, a)", False), ("(obs, a, a-1, a-2)", True)):
        train, test = pairs(data, with_history)
        zero = float(np.mean(np.linalg.norm(test[1], axis=-1)))
        results = [fit(train, test, jax.random.PRNGKey(seed)) for seed in range(2)]
        print(f"{name:22s} train {np.mean([r[0] for r in results]):.4f}  held-out {np.mean([r[1] for r in results]):.4f}"
              f"  (per seed {[round(r[1], 4) for r in results]}; predicting no move: {zero:.4f}) step units")
