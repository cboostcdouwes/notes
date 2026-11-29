CELL_SENTINEL = np.iinfo(np.int32).max  # the key of an unused slot of a fixed-capacity table of cells
CONFIRMED = 1.0  # full steps: a near cell counts for a leg where its walked path is at most this over the learned time
CELL_CAPACITY = 2048  # cells a learner keeps (`make_cells`); the cells of the smallest keys are kept when more are walked


class Cells(NamedTuple):
    """Places as cells of a fixed size on the moved coordinates, joined only where a stored step walked from one into
    the next (`cells`): what the experience shows, with no learned time across a wall or a one-way door."""
    keys: jax.Array     # (N,) each walked cell's key, sorted; `CELL_SENTINEL` in unused slots, last
    centres: jax.Array  # (N, observation) the mean stored observation in each cell
    paths: jax.Array    # (N, N) the shortest walked path from each cell to each other, in learned time; inf where none
    onward: jax.Array   # (N, CELL_ONWARD) each cell itself and the cells a stored step walked into from it, padded
    #                     with itself
    steps: jax.Array    # (N, CELL_ONWARD) the learned time of each of those walked edges (0 for the cell itself)


def cell_keys(observations, size: float, moved: int | None, xp=jnp):
    """Each observation's cell key: the floor of its first `moved` coordinates (all with None) over `size`."""
    coordinates = observations if moved is None else observations[..., :moved]
    index = xp.floor(coordinates / size).astype(xp.int32) + CELL_BASE // 2
    return sum(index[..., axis] * CELL_BASE ** axis for axis in range(index.shape[-1]))


def _successors(matrix: jax.Array) -> tuple[jax.Array, jax.Array]:
    """Each cell itself and its `CELL_ONWARD - 1` cheapest walked successors in a dense matrix of edge weights, padded
    with itself, and those edges' weights (0 for itself)."""
    values, successors = jax.lax.top_k(-matrix, CELL_ONWARD - 1)
    own = jnp.arange(matrix.shape[0])[:, None]
    walked = jnp.isfinite(values)
    return (jnp.concatenate([own, jnp.where(walked, successors, own)], axis=1).astype(jnp.int32),
            jnp.concatenate([jnp.zeros_like(own, dtype=matrix.dtype), jnp.where(walked, -values, 0.0)], axis=1))


def walked_cells(embed, between, observations, valid, follows, following, size: float, moved: int | None,
                 capacity: int = CELL_CAPACITY) -> Cells:
    """The cells of `observations` (M, observation) where `valid`, joined from m to `following[m]` where `follows[m]`
    (a stored step walked from one to the other), each walked edge weighed by the learned time `between(embed(a),
    embed(b))` between the two cells' centres. Fixed shapes, so it runs inside a learner's step."""
    keys = jnp.where(valid, cell_keys(observations, size, moved), CELL_SENTINEL)
    ordered = jnp.sort(keys)
    first = jnp.concatenate([jnp.array([True]), ordered[1:] != ordered[:-1]]) & (ordered != CELL_SENTINEL)
    slot = jnp.cumsum(first) - 1
    unique = jnp.full(capacity, CELL_SENTINEL, jnp.int32).at[jnp.where(first, slot, capacity)].set(ordered, mode="drop")
    index = jnp.clip(jnp.searchsorted(unique, keys), 0, capacity - 1)
    inside = valid & (unique[index] == keys)
    counts = jax.ops.segment_sum(inside.astype(observations.dtype), index, capacity)
    centres = (jax.ops.segment_sum(jnp.where(inside[:, None], observations, 0.0), index, capacity)
               / jnp.maximum(counts, 1)[:, None])
    marks = jax.vmap(embed)(centres)
    start, end = index, index[following]
    edge = follows & inside & inside[following] & (start != end)
    weights = jnp.where(edge, jnp.maximum(jax.vmap(between)(marks[start], marks[end]), 1e-6), jnp.inf)
    matrix = jnp.full((capacity, capacity), jnp.inf).at[start, end].min(weights)
    onward, steps = _successors(matrix)
    return Cells(unique, centres, shortest_paths(matrix), onward, steps)


def cells_from_networks(stored: dict) -> Cells:
    """The cells a learner's networks hold (`make_cells`), their shortest paths found again from the walked edges."""
    (keys, centres), (onward, steps) = stored["cells"]
    onward = onward.astype(jnp.int32)
    n = keys.shape[0]
    matrix = jnp.full((n, n), jnp.inf).at[jnp.arange(n)[:, None], onward].min(jnp.where(steps > 0, steps, jnp.inf))
    return Cells(keys.astype(jnp.int32), centres, shortest_paths(matrix), onward, steps)


def cell_time(embed, between, found: Cells, radius, size: float, moved: int | None, softness: float = 0.0,
              untrusted_weight=UNTRUSTED, direct: float = 0.0):
    """T(s, g) over walked cells, with the learned time only for a route's first and last legs:
    min over cells c a route of s starts from and cells c' it ends in of u(d(s, c)) + P(c, c') + u(d(c', g)), and
    u(d(s, g)) where c = c'; P is the walked shortest path. The cells near an end are its own cell and the cells next
    to it (one cell along each hashed coordinate), and for a start also the cells a stored step walked into from its
    own (`Cells.onward`). Where the end's own cell was walked, only those near cells count whose walked path from it
    (to it, for the goal) is at most `CONFIRMED` full steps longer than the learned time between the two cells'
    centres: the learned time is trusted for a leg only where walking confirms it, so a leg never crosses a wall or a
    one-way door that no step crossed, while in the open the near cells make T change smoothly with s. u =
    `untrusted`; a soft minimum with `softness` as in `embedded_time`; u(d(s, g)) where no route is found. With
    `direct` above 0 (full steps), d(s, g) is a route too, `untrusted` beyond that many full steps. Only the few cells
    a pair touches are embedded."""
    import itertools

    u = lambda d: untrusted(d, radius, untrusted_weight)
    step = radius / RADIUS
    hashed = found.centres.shape[-1] if moved is None else moved
    shifts = jnp.asarray([sum(offset * CELL_BASE ** axis for axis, offset in enumerate(offsets))
                          for offsets in itertools.product((-1, 0, 1), repeat=hashed)], jnp.int32)

    def cell_of(key):
        index = jnp.clip(jnp.searchsorted(found.keys, key), 0, found.keys.shape[0] - 1)
        return index, found.keys[index] == key

    def near(observation, onward: bool, outward: bool):
        """The cells a route of `observation` begins (`outward`) or ends in, which of them count, and their embeddings."""
        own, walked = cell_of(cell_keys(observation, size, moved))
        around, known = jax.vmap(cell_of)(cell_keys(observation, size, moved) + shifts)
        cells = jnp.concatenate([around, found.onward[own]]) if onward else around
        counts = jnp.concatenate([known, jnp.full(found.onward.shape[1], walked)]) if onward else known
        marks = jax.vmap(embed)(found.centres[cells])
        own_mark = embed(found.centres[own])
        learned = (jax.vmap(lambda mark: between(own_mark, mark))(marks) if outward
                   else jax.vmap(lambda mark: between(mark, own_mark))(marks))
        walked_path = found.paths[own, cells] if outward else found.paths[cells, own]
        confirmed = walked_path <= learned + CONFIRMED * step
        return cells, counts & (~walked | confirmed), marks

    def through(state, goal):
        here, there = embed(state), embed(goal)
        finals, final_counts, final_marks = near(goal, False, False)
        last = jnp.where(final_counts, u(jax.vmap(lambda mark: between(mark, there))(final_marks)), jnp.inf)
        starts, start_counts, start_marks = near(state, True, True)
        first = jnp.where(start_counts, u(jax.vmap(lambda mark: between(here, mark))(start_marks)), jnp.inf)
        routes = first[:, None] + found.paths[starts][:, finals] + last[None, :]
        routes = jnp.where(starts[:, None] == finals[None, :], u(between(here, there)), routes)
        routes = jnp.where(start_counts[:, None] & final_counts[None, :], routes, jnp.inf).ravel()
        if direct:
            routes = jnp.concatenate([routes, untrusted(between(here, there), direct * step, untrusted_weight)[None]])
        if softness:
            temperature = softness * step
            best = -temperature * jax.nn.logsumexp(-routes / temperature)
        else:
            best = jnp.min(routes)
        return jnp.where(jnp.isfinite(best), best, u(between(here, there)))

    return through


def make_cells(config, environment):
    """The walked cells as a learned part (`gcrl.parts`): no gradient; when the graph is built (`builds_at`) it builds
    `walked_cells` of cells `graph_cells` full steps wide over the learners' ring stores, given among `learned` as
    "experience" (one ring per environment), weighed by the time-to-goal of before the step."""
    from gcrl import time_to_goal
    from gcrl.parts import Part

    size = config.graph_cells * float(environment.step_scale)
    moved = moved_coordinates(environment)
    observation = environment.observation_low.shape[0]
    asked = time_to_goal.distance(config, environment)

    def init(key):
        return Cells(jnp.full(CELL_CAPACITY, CELL_SENTINEL, jnp.int32), jnp.zeros((CELL_CAPACITY, observation)),
                     jnp.full((CELL_CAPACITY, CELL_CAPACITY), jnp.inf),
                     jnp.tile(jnp.arange(CELL_CAPACITY, dtype=jnp.int32)[:, None], (1, CELL_ONWARD)),
                     jnp.zeros((CELL_CAPACITY, CELL_ONWARD)))

    def build(rings, encoder):
        environments, capacity = rings.rollout.shape
        slot = jnp.arange(capacity)
        valid = slot[None, :] < rings.written[:, None]
        after = (slot + 1) % capacity
        newest = (rings.head - 1) % capacity
        follows = (valid & valid[:, after] & (rings.rollout == rings.rollout[:, after])
                   & (slot[None, :] != newest[:, None]))
        following = (jnp.arange(environments)[:, None] * capacity + after[None, :]).ravel()
        embed = lambda o: asked.embedding(encoder, o)
        return walked_cells(embed, time_to_goal.between, rings.states.reshape(-1, observation), valid.ravel(),
                            follows.ravel(), following, size, moved)

    def update(state, policy, batch, key, learning, learned, step):
        due = builds_at(config, step)
        state = jax.lax.cond(due, lambda _: build(learned["experience"], learned["time_to_goal"].encoder),
                             lambda kept: kept, state)
        return state, batch.weights

    def networks(state):
        return {"cells": [(state.keys, state.centres), (state.onward, state.steps)]}

    return Part(init, update, networks, {}, draws=False)
