"""Decoder probe, black box: learned step distances on the predictive code, and a goal compass that plays with them.

Bed: layout-02, step 0.5, resets every 100 steps, `embedded-blob+embedded-noisy+curved-actions` (16 features, 4-D
actions through an unknown map), curved map scaled by 1/sqrt(inputs). Data: random play (actions uniform in the 4-D
unit ball), 64 environments x 3000 steps, the last fifth held out; true positions used for scoring only.

Nothing about the environment is assumed. Three learned parts:
  code       the predictive code of `decoder_rank.py` without penalty: encoder obs -> 8, forward model f(z, a) giving
             the next code z + f(z, a), InfoNCE.
  distance   an interval quasimetric (`gcrl.time_to_goal.between`, 16 components x 8) on an MLP of the frozen code, taught
             as the project's time-to-goal: d(s, s') <= 1 for a step, d(s, g) <= k for g reached k steps later in the
             same stretch, pushed up by PUSH (capped at LONGEST), the bounds' weight a multiplier (rate BOUND_RATE,
             tolerance BOUND_TOLERANCE steps).
  raw        the same distance head reading the raw observation, for comparison.
Measures (held out, 4000 random pairs of test states): Spearman rank correlation with the true number of steps
(geodesic / step length), and the median ratio learned / true, overall and for pairs at most 10 steps apart; the same
correlation for Euclidean distance in the code. Compass: 256 tasks from `draw_task` (goals shown without noise);
each step the agent tries CANDIDATES random full-length 4-D actions, predicts each next code with f, and takes the one
with the least d(next code, goal code); success when the true distance falls under one step within ROLLOUT steps.
Compared with random actions on the same tasks.
Run from the repository: uv run python <this file>
"""
import jax
import jax.numpy as jnp
import numpy as np
import optax

from decoder_probe import mlp, mlp_init
from decoder_rank import fit
from gcrl.environment import maze
from gcrl.time_to_goal import between

LAYOUT, STEP, MAX_STEPS = "layout-02", 0.5, 100
VARIANT = "embedded-blob+embedded-noisy+curved-actions"
ENVS, STEPS = 64, 3000
COMPONENTS, INTERVALS = 16, 8
PUSH, LONGEST, BOUND_RATE, BOUND_TOLERANCE = 0.1, 200.0, 0.1, 0.05
TRAIN_STEPS, BATCH = 20000, 512
CANDIDATES, ROLLOUT, TASKS = 32, 200, 256


def collect(env, seed=0):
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
                                    position=state.inner.position)

    _, data = jax.lax.scan(one, (obs0, state0), jax.random.split(jax.random.PRNGKey(seed + 1), STEPS))
    return {k: np.asarray(v).swapaxes(0, 1) for k, v in data.items()}      # (envs, steps, ...)


def stretches(reset):
    """(envs, steps): how many steps follow each index within its stretch (a reset or the end closes it)."""
    left = np.zeros(reset.shape, np.int32)
    for t in range(reset.shape[1] - 2, -1, -1):
        left[:, t] = np.where(reset[:, t], 0, left[:, t + 1] + 1)
    return left


def distance_head(inputs, seed):
    return mlp_init(jax.random.PRNGKey(seed), [inputs, 256, 256, COMPONENTS * INTERVALS])


def embed(p, x):
    return mlp(p, x).reshape(x.shape[0], COMPONENTS, INTERVALS)


pairwise = jax.vmap(between)


def train_distance(features, left, seed):
    """features: (envs, steps, n) of the training part; left: (envs, steps)."""
    envs, steps, n = features.shape
    flat = jnp.asarray(features.reshape(envs * steps, n))
    starts = np.flatnonzero(left.reshape(-1) > 0)
    left_flat = jnp.asarray(left.reshape(-1))
    starts_j = jnp.asarray(starts)
    params = distance_head(n, seed)
    opt = optax.adam(optax.cosine_decay_schedule(3e-4, TRAIN_STEPS))
    opt_state = opt.init(params)

    @jax.jit
    def update(p, s, weight, key):
        k_t, k_k = jax.random.split(key)
        i = starts_j[jax.random.randint(k_t, (BATCH,), 0, starts_j.shape[0])]
        k = 1 + jnp.floor(jax.random.uniform(k_k, (BATCH,)) * jnp.minimum(left_flat[i], 99)).astype(jnp.int32)

        def loss(q):
            here, after, there = embed(q, flat[i]), embed(q, flat[i + 1]), embed(q, flat[i + k])
            near, far, step = pairwise(here, there), pairwise(here, jnp.roll(there, 1, 0)), pairwise(here, after)
            above = jax.nn.relu(step - 1.0) ** 2 + jax.nn.relu(near - k) ** 2
            pushed = jnp.minimum(near, LONGEST) + jnp.minimum(far, LONGEST)
            return jnp.mean(weight * above - PUSH * pushed), jnp.mean(above)

        (_, excess), g = jax.value_and_grad(loss, has_aux=True)(p)
        u, s = opt.update(g, s, p)
        weight = jnp.maximum(weight + BOUND_RATE * (excess - BOUND_TOLERANCE ** 2), 0.0)
        return optax.apply_updates(p, u), s, weight, excess

    weight, key = jnp.asarray(1.0), jax.random.PRNGKey(seed)
    for t in range(TRAIN_STEPS):
        key, k = jax.random.split(key)
        params, opt_state, weight, excess = update(params, opt_state, weight, k)
        if t % 5000 == 0 or t == TRAIN_STEPS - 1:
            print(f"    step {t:5d} bound excess {float(excess):.4f} weight {float(weight):.2f}", flush=True)
    return params


def spearman(a, b):
    rank = lambda x: np.argsort(np.argsort(x))
    return np.corrcoef(rank(a), rank(b))[0, 1]


def main():
    env, plain = maze(LAYOUT, STEP, MAX_STEPS, VARIANT), maze(LAYOUT, STEP, MAX_STEPS)
    dims = env.action_dimensions
    data = collect(env)
    cut = int(0.8 * STEPS)
    train_part = {k: v[:, :cut] for k, v in data.items()}
    test = {k: v[:, cut:].reshape(-1, *v.shape[2:]) for k, v in data.items()}
    flat_train = {k: v.reshape(-1, *v.shape[2:]) for k, v in train_part.items()}
    flat_train = {k: v[~flat_train["reset"]] for k, v in flat_train.items()}
    left = stretches(train_part["reset"])

    print("predictive code:", flush=True)
    code_params = fit(flat_train, dims, 0.0, return_params=True)
    encode_j = lambda o: mlp(code_params["enc"], o)
    forward_j = lambda z, a: mlp(code_params["fwd"], jnp.concatenate([z, a], -1))
    encode = lambda o: np.asarray(encode_j(jnp.asarray(o)))
    codes = encode(train_part["obs"].reshape(-1, train_part["obs"].shape[-1])).reshape(ENVS, cut, -1)

    print("distance on the code:", flush=True)
    on_code = train_distance(codes, left, seed=1)
    print("distance on the raw observation:", flush=True)
    on_raw = train_distance(train_part["obs"], left, seed=2)

    rng = np.random.default_rng(3)
    a, b = rng.choice(len(test["obs"]), 4000), rng.choice(len(test["obs"]), 4000)
    truth = np.asarray(jax.vmap(plain.true_steps)(jnp.asarray(test["position"][a]), jnp.asarray(test["position"][b])))
    za, zb = encode(test["obs"][a]), encode(test["obs"][b])
    learned = {
        "on code": np.asarray(pairwise(embed(on_code, jnp.asarray(za)), embed(on_code, jnp.asarray(zb)))),
        "on raw obs": np.asarray(pairwise(embed(on_raw, jnp.asarray(test["obs"][a])),
                                          embed(on_raw, jnp.asarray(test["obs"][b])))),
        "code Euclidean": np.linalg.norm(za - zb, axis=-1),
    }
    near = truth <= 10
    lines = [f"  true steps of the pairs: median {np.median(truth):.1f}, {near.mean():.2f} within 10"]
    for name, d in learned.items():
        ratio = "" if name == "code Euclidean" else (f", median learned/true {np.median(d / np.maximum(truth, 1e-6)):.2f}"
                                                     f" (within 10: {np.median(d[near] / np.maximum(truth[near], 1e-6)):.2f})")
        lines.append(f"  {name:15s} Spearman {spearman(d, truth):.3f} (within 10: {spearman(d[near], truth[near]):.3f})"
                     + ratio)

    print("compass:", flush=True)
    tasks = jax.random.split(jax.random.PRNGKey(7), TASKS)
    starts, goals = jax.vmap(env.draw_task)(tasks)
    goal_positions = jax.vmap(lambda g: plain.observed_position(env.observed_position(g)))(goals)
    goal_embedding = embed(on_code, jnp.asarray(encode(np.asarray(goals))))

    def act(key, obs, compass):
        direction = jax.random.normal(key, (TASKS, CANDIDATES, dims))
        direction /= jnp.linalg.norm(direction, axis=-1, keepdims=True)
        if not compass:
            return direction[:, 0]
        z = encode_j(obs)                                                      # (TASKS, 8)
        guess = z[:, None] + forward_j(jnp.repeat(z[:, None], CANDIDATES, 1), direction)
        d = jax.vmap(lambda g, emb: pairwise(emb, jnp.broadcast_to(g, emb.shape)))(
            goal_embedding, embed(on_code, guess.reshape(-1, guess.shape[-1])).reshape(TASKS, CANDIDATES, COMPONENTS,
                                                                                       INTERVALS))
        return jnp.take_along_axis(direction, jnp.argmin(d, 1)[:, None, None], 1)[:, 0]

    def play(compass):
        state, obs = starts, jax.vmap(env.observe)(starts)

        @jax.jit
        def one(carry, key):
            state, obs, done = carry
            action = act(key, obs, compass)
            state = jax.vmap(env.move)(jax.random.split(jax.random.fold_in(key, 1), TASKS), state, action)
            obs = jax.vmap(env.observe)(state)
            gap = jax.vmap(plain.true_steps)(state.inner.position, goal_positions)
            return (state, obs, done | (gap < 1.0)), gap

        (_, _, done), gaps = jax.lax.scan(one, (state, obs, jnp.zeros(TASKS, bool)), jax.random.split(
            jax.random.PRNGKey(11), ROLLOUT))
        return np.asarray(done), np.asarray(gaps)

    start_gap = np.asarray(jax.vmap(plain.true_steps)(starts.inner.position, goal_positions))
    for name, compass in (("compass", True), ("random", False)):
        done, gaps = play(compass)
        first = np.where(done, np.argmax(np.asarray(gaps) < 1.0, axis=0) + 1, ROLLOUT)
        lines.append(f"  {name:8s} reached {done.mean():.2f} of {TASKS} tasks within {ROLLOUT} steps; median steps "
                     f"taken / true steps for the reached {np.median(first[done] / np.maximum(start_gap[done], 1)):.2f}"
                     f"; median true steps left at the end {np.median(gaps[-1]):.1f} (start {np.median(start_gap):.1f})")
    print("\nRESULTS (held out)\n" + "\n".join(lines))


if __name__ == "__main__":
    main()
