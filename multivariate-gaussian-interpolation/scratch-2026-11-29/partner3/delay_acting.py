"""K18 (delay 2 + own actions 2 + areas), where acting loses: the run's area-time towers fitted afresh to the exact
delayed time (partner 2's `delay_fit.py`, the fitting copied), then the evaluation runs acted on with the towers as
trained and as fitted, per run: whether it enters the area, the step of first entry, the share of later steps spent
outside (leaving), the steps standing still (moving under a tenth of a step) before entering, and J^record.

usage: delay_acting.py RUN_ID [FIT_STEPS]"""
import sys
from dataclasses import replace
import jax, jax.numpy as jnp, numpy as np, optax
import gcrl
from gcrl import evaluation, learner, networks, runs, time_to_area
from gcrl.checks import config_of
from gcrl.training import environment_of
from gcrl.environment import world

run = sys.argv[1]
fit_steps = int(sys.argv[2]) if len(sys.argv) > 2 else 10_000
root = runs.repository(runs.working_tree())
record = next(r for r in runs.records(root) if r["id"] == runs.known(root, run))
config = config_of(record)
env = environment_of(record["layout"], config)
plain = world(record["layout"], config.step_length, 0, goal_map="position")
k = config.own_actions
folder = runs.tier_folder(root, "large", runs.with_outputs(root, record)) / "networks"
with np.load(sorted(folder.glob("*.npz"))[-1]) as arrays:
    stored = runs.networks_from(dict(arrays))
seen = runs.experience(root, run)["position"]


def true_time(observation, goal):
    position, queue = observation[:2], observation[2:].reshape(k, 2)

    def body(carry, action):
        pos, done, t = carry
        inside = plain.goal.true_steps(pos, goal) <= 0
        return (plain.true_step(pos, action), done | inside, t + jnp.where(done | inside, 0, 1)), None
    (pos, done, t), _ = jax.lax.scan(body, (position, jnp.asarray(False), jnp.asarray(0.0)), queue)
    return jnp.where(done, t, t + plain.goal.true_steps(pos, goal))


true_batched = jax.jit(lambda o, g: jax.lax.map(lambda og: true_time(*og), (o, g), batch_size=50))
time_of = time_to_area.asker(config, env)
score = evaluation.make_scoring(config, env)
settling = replace(config, settle_steps=4, settle_within=0.5)
members = next(iter(stored.values()))[0][0].shape[0]
rng = np.random.default_rng(0)
goals_all = np.asarray(jax.vmap(env.goal.draw_task)(jax.random.split(jax.random.PRNGKey(7), 400))[1])
score_shown = evaluation.make_scoring(config, env, shown=50)
L = float(env.step_scale)
inside_of = jax.jit(jax.vmap(jax.vmap(lambda pos, goal: plain.goal.true_steps(pos, goal) <= 0, (0, None))))


def behaviour(shown):
    paths = np.asarray(shown["observations"])[..., :2]
    starts = np.asarray(shown["start"])[:, :2]
    goals = np.asarray(shown["goal"])
    inside = np.asarray(inside_of(jnp.asarray(paths), jnp.asarray(goals)))
    entered = inside.any(1)
    first = np.where(entered, inside.argmax(1), -1)
    leave = [1 - inside[i, first[i]:].mean() for i in range(len(goals)) if entered[i]]
    full = np.concatenate([starts[:, None], paths], 1)
    moved = np.linalg.norm(np.diff(full, axis=1), axis=-1) / L
    still = [float(np.mean(moved[i, :first[i]] < 0.1)) if entered[i] and first[i] > 0 else float(np.mean(moved[i] < 0.1))
             for i in range(len(goals))]
    per_run = np.asarray(shown["shortfall_on_record"])
    return (f"entered {entered.mean():.2f}, first entry median {np.median(first[entered]) if entered.any() else -1:.0f}, "
            f"after entry outside {np.mean(leave) if leave else 0:.2f} (runs leaving {np.mean([l > 0 for l in leave]) if leave else 0:.2f}), "
            f"standing before entry {np.mean(still):.2f}; J^record of runs that enter {per_run[entered].mean():.3f}, "
            f"that never do {per_run[~entered].mean() if (~entered).any() else 0:.3f} ({(~entered).sum()} runs)")


for member in range(members):
    trained = {key: [(jnp.asarray(w[member]), jnp.asarray(b[member])) for w, b in layers] for key, layers in stored.items()}
    states = seen[member, :, 0].astype(np.float32)
    pick = states[rng.integers(0, len(states), 100_000)]
    goals = goals_all[rng.integers(0, len(goals_all), 100_000)].astype(np.float32)
    T = np.asarray(true_batched(jnp.asarray(pick), jnp.asarray(goals)))
    keep = np.isfinite(T) & (T > 0)
    S, G, Y = (jnp.asarray(x[keep]) for x in (pick, goals, T))
    keys = jax.random.split(jax.random.PRNGKey(1), 3)
    observed, asked = env.observation_low.shape[0], goals.shape[1]
    towers = {time_to_area.NAMES[0]: networks.init(keys[0], [observed, *config.hidden, time_to_area.EMBEDDING]),
              time_to_area.NAMES[1]: networks.init(keys[1], [asked, *config.hidden, time_to_area.EMBEDDING]),
              time_to_area.NAMES[2]: networks.init(keys[2], [3 * time_to_area.EMBEDDING, *time_to_area.HEAD, 1])}
    optimiser = optax.adam(config.learning_rate)
    opt_state = optimiser.init(towers)

    @jax.jit
    def fit(towers, opt_state, key):
        i = jax.random.randint(key, (config.batch_size,), 0, Y.shape[0])
        loss = lambda t: jnp.mean((jax.vmap(time_of(t))(S[i], G[i]) - Y[i]) ** 2)
        value, grads = jax.value_and_grad(loss)(towers)
        updates, opt_state = optimiser.update(grads, opt_state)
        return optax.apply_updates(towers, updates), opt_state, value

    key = jax.random.PRNGKey(2)
    for number in range(fit_steps):
        key, sub = jax.random.split(key)
        towers, opt_state, value = fit(towers, opt_state, sub)
    print(f"member {member}: {Y.shape[0]} pairs, fit error {float(value):.3f} steps^2", flush=True)
    for name, used, acting in (("as trained", trained, config), ("fitted", {**trained, **towers}, config)):
        J, JR, shown = jax.jit(lambda: score_shown(learner.acting_policy(acting, env, used)))()
        print(f"  {name}: J {float(J):.3f} J^record {float(JR):.3f}; {behaviour(shown)}", flush=True)
