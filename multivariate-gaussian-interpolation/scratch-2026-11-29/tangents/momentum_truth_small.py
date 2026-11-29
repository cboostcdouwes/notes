"""(Copy of p2/momentum_truth.py with the successor table built in batches of 1,024, to fit 6 GB on the CPU.)
The true time to an area under momentum on layout-01, by value iteration over cells of position and velocity, and
the evaluation runs of a momentum run scored with it.

Cells: positions on a grid of POSITION units over the free space, velocities on a grid of VELOCITY (in full-length
actions) inside the unit disc. From each cell's representative state every action of ACTIONS is stepped exactly
(the plain maze's own step with the velocity the action leaves, as `difficulties.with_momentum` does) and the state
it lands in is rounded to its cell. The time to an area is 0 in cells whose position holds it, else 1 + the least
over the actions; iterated until nothing changes. A run's states are rounded to cells and scored as
`evaluation.run_scores` does, with the cost the true time in step lengths and the best step one step less.

usage: momentum_truth.py RUN_ID [RUN_ID ...]    (runs on layout-01 with --variant momentum --goal-map position)
"""
import sys

import jax
import jax.numpy as jnp
import numpy as np

import gcrl
from gcrl import evaluation, learner, runs
from gcrl.checks import config_of
from gcrl.difficulties import MOMENTUM_GAIN, within_ball
from gcrl.environment import world
from gcrl.training import environment_of

POSITION = 1 / 16   # units
VELOCITY = 1 / 8    # full-length actions
ACTIONS = 16        # full-length directions, and the zero action
ITERATIONS = 200

plain = world("layout-01", 0.5, 0)
L = float(plain.step_scale)
size = int(round(float(plain.observation_high[0]) / POSITION))
centres = (np.arange(size) + 0.5) * POSITION
px, py = np.meshgrid(centres, centres, indexing="ij")
grid_positions = np.stack([px.ravel(), py.ravel()], -1)
free = np.asarray(jax.jit(jax.vmap(plain.observed_cell))(jnp.asarray(grid_positions, jnp.float32))) >= 0
position_index = np.full(size * size, -1, np.int64)
position_index[free] = np.arange(free.sum())
positions = grid_positions[free]
# a position rounded into a wall's cell (a state on a wall's edge) belongs to the nearest free cell
free_grid = free.reshape(size, size)
for i, j in zip(*np.nonzero(~free_grid)):
    best = None
    for di in range(-3, 4):
        for dj in range(-3, 4):
            a, b = i + di, j + dj
            if 0 <= a < size and 0 <= b < size and free_grid[a, b] and (best is None or di * di + dj * dj < best[0]):
                best = (di * di + dj * dj, a * size + b)
    if best is not None:
        position_index[i * size + j] = position_index[best[1]]
reach = int(round(1 / VELOCITY))
vv = np.arange(-reach, reach + 1) * VELOCITY
vx, vy = np.meshgrid(vv, vv, indexing="ij")
velocities = np.stack([vx.ravel(), vy.ravel()], -1)
inside_disc = np.linalg.norm(velocities, axis=-1) <= 1 + 1e-9
velocity_index = np.full(len(velocities), -1, np.int64)
velocity_index[inside_disc] = np.arange(inside_disc.sum())
velocities = velocities[inside_disc]
P, V = len(positions), len(velocities)
print(f"{P} positions x {V} velocities = {P * V} cells", flush=True)
angles = np.arange(ACTIONS) * 2 * np.pi / ACTIONS
actions = np.concatenate([np.stack([np.cos(angles), np.sin(angles)], -1), np.zeros((1, 2))])


def cell_of(position, velocity):
    """The cell index of a state, -1 off the free grid."""
    column = jnp.clip(jnp.floor(position / POSITION).astype(jnp.int32), 0, size - 1)
    p = jnp.asarray(position_index)[column[..., 0] * size + column[..., 1]]
    k = jnp.clip(jnp.round(velocity / VELOCITY).astype(jnp.int32) + reach, 0, 2 * reach)
    v = jnp.asarray(velocity_index)[k[..., 0] * (2 * reach + 1) + k[..., 1]]
    v = jnp.where(v < 0, jnp.asarray(velocity_index)[reach * (2 * reach + 1) + reach], v)  # outside the disc: rare
    return jnp.where(p < 0, -1, p * V + v)


@jax.jit
def successors(position, velocity):
    def one(action):
        moving = within_ball(velocity + MOMENTUM_GAIN * action)
        after = plain.true_step(position, moving)
        return cell_of(after, within_ball((after - position) / L))
    return jax.vmap(one)(jnp.asarray(actions, jnp.float32))


states_p = jnp.asarray(np.repeat(positions, V, axis=0), jnp.float32)
states_v = jnp.asarray(np.tile(velocities, (P, 1)), jnp.float32)
nexts = np.asarray(jax.lax.map(lambda pv: successors(*pv), (states_p, states_v), batch_size=1024))
lost = (nexts < 0).mean()
print(f"successor table {nexts.shape}, off the grid {lost:.5f}", flush=True)
nexts = jnp.asarray(np.where(nexts < 0, np.arange(P * V)[:, None], nexts), jnp.int32)
cell_positions = jnp.asarray(np.repeat(positions, V, axis=0), jnp.float32)


@jax.jit
def true_time(goal):
    """Steps to the area `goal` (point, radius) from every cell."""
    inside = jnp.linalg.norm(cell_positions - goal[:2], axis=-1) <= goal[2]
    start = jnp.where(inside, 0.0, jnp.inf)

    def sweep(_, values):
        return jnp.where(inside, 0.0, 1.0 + jnp.min(values[nexts], axis=1))
    return jax.lax.fori_loop(0, ITERATIONS, sweep, start)  # inf where the area cannot be reached


def scores(times, starts, observations, goal_radius_reach):
    """J and J^record of one run, as `evaluation.run_scores`, with the true time as the cost."""
    path = np.concatenate([starts[None], observations])
    cells = np.asarray(cell_of(jnp.asarray(path[:, :2]), jnp.asarray(path[:, 2:])))
    cost = L * np.asarray(times)[cells]
    if not np.all(np.isfinite(cost)):
        print("  a run passes cells from which the area is not reached", flush=True)
        cost = np.where(np.isfinite(cost), cost, np.nanmax(np.where(np.isfinite(cost), cost, np.nan)))
    before, after = cost[:-1], cost[1:]
    best = np.maximum(before - L, 0.0)
    record = np.minimum.accumulate(np.concatenate([before[:1], after]))
    on_record = (before - best) - (record[:-1] - record[1:])
    arrived = np.cumsum(before <= goal_radius_reach) > 0
    return float(np.mean(after - best)), float(np.mean(np.where(arrived, 0.0, on_record)))


if __name__ == "__main__":
    root = runs.repository(runs.working_tree())
    for run in sys.argv[1:]:
        record = next(r for r in runs.records(root) if r["id"] == runs.known(root, run))
        config = config_of(record)
        environment = environment_of(record["layout"], config)
        folder = runs.tier_folder(root, "large", runs.with_outputs(root, record)) / "networks"
        with np.load(sorted(folder.glob("*.npz"))[-1]) as arrays:
            stored = runs.networks_from(dict(arrays))
        networks = {key: [(jnp.asarray(w[0]), jnp.asarray(b[0])) for w, b in layers] for key, layers in stored.items()}
        score = evaluation.make_scoring(config, environment, config.eval_runs)
        J, JR, shown = jax.jit(lambda: score(learner.acting_policy(config, environment, networks)))()
        found = []
        for r in range(config.eval_runs):
            goal = np.asarray(shown["goal"][r])
            times = true_time(jnp.asarray(goal, jnp.float32))
            found.append(scores(times, np.asarray(shown["start"][r]), np.asarray(shown["observations"][r]),
                                float(environment.reach)))
        found = np.asarray(found)
        print(f"{run}: as scored J {float(J):.3f} J^record {float(JR):.3f}; with the true time over position and "
              f"velocity J {found[:, 0].mean():.3f} J^record {found[:, 1].mean():.3f}", flush=True)
        # the learned time against the truth on the runs' own states, and the truth at rest against the plain time
        from gcrl import time_to_area
        towers = {name: networks[name] for name in time_to_area.NAMES}
        asked = time_to_area.asker(config, environment)(towers)
        learned_all, true_all, rest_true, rest_plain = [], [], [], []
        plain_map = world("layout-01", 0.5, 0, goal_map="position")
        for r in range(config.eval_runs):
            goal = jnp.asarray(np.asarray(shown["goal"][r]), jnp.float32)
            times = np.asarray(true_time(goal))
            path = np.asarray(shown["observations"][r])
            cells = np.asarray(cell_of(jnp.asarray(path[:, :2]), jnp.asarray(path[:, 2:])))
            learned_all.append(np.asarray(jax.vmap(asked, (0, None))(jnp.asarray(path), goal)))
            true_all.append(times[cells])
            start = np.asarray(shown["start"][r])
            rest_true.append(times[int(cell_of(jnp.asarray(start[:2]), jnp.asarray(start[2:])))])
            rest_plain.append(float(plain_map.goal.true_steps(jnp.asarray(start[:2]), goal)))
        Lr, Tr = np.concatenate(learned_all), np.concatenate(true_all)
        ok = np.isfinite(Tr) & (Tr > 0)
        scale = np.median(Lr[ok & (Tr <= 6)] / Tr[ok & (Tr <= 6)])
        print(f"  truth at the starts (at rest) minus the plain time: median {np.median(np.subtract(rest_true, rest_plain)):.2f} "
              f"steps, least {np.min(np.subtract(rest_true, rest_plain)):.2f}")
        print(f"  learned against true on the runs' states outside the area: n {ok.sum()}, corr {np.corrcoef(Lr[ok], Tr[ok])[0, 1]:.3f}, "
              f"scale {scale:.2f}")
        for low, high in [(1, 3), (3, 6), (6, 10), (10, 20), (20, 60)]:
            pick = ok & (Tr >= low) & (Tr < high)
            if pick.sum() > 5:
                print(f"  true {low}-{high}: n {pick.sum()}, learned / scale / true median {np.median(Lr[pick] / scale / Tr[pick]):.2f}")
