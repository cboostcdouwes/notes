"""The explorers: reference lines for seeing (`PLAN.md`, *Measures*), as rungs of a ladder that each know one
thing less.

Both know that an action is a displacement of up to one step length, that the position is the observation's first
two coordinates, and nothing of the walls. Each stops when nothing it could walk to is left.

`rung="grid"`, *the explorer*, knows that the world is a grid of cells of one step length over the observation's
bounds. It marks a cell free once it has been in it, and the side between two cells blocked once a step aimed
across it did not end where it was aimed. It always walks to the nearest cell it has not been in, by path length
over the sides not known to be blocked, one side per step, from cell centre to cell centre; ties go to the first
found, searching right, up, left, down. It stops when no such cell can be reached.

A step from inside one cell towards the centre of the next stays in the two cells, which together are a
rectangle: when both are free it ends exactly where it was aimed, so a step that ends elsewhere proves
the side is blocked. A position on the side between two cells counts as in the cell the explorer was
already in. A blocked step can also be turned around a corner, out of the cell it was taken from; the
explorer then cannot tell which cell it is in, and walks back to the centre of the one it was taken from
before it goes on.

`rung="places"` knows neither the grid nor F. A *place* is a disc of half a step length around a position it has
been at; a position is known if it lies in a place. It steps only in 8 directions, a full step each, east first
and counter-clockwise by 45 degrees. A direction is open at a position if it has not tried a step in it from within
half a step of there. It plans exactly over the free space it has crossed: a graph whose nodes are the positions it
has been at and whose edges are the steps it took, weighted by their length, each walked forward by the action it
was taken with and back by aiming at the node it came from. It walks by shortest path to the nearest node with an
open direction whose aimed end is not known (ties to the node found first, then the first such direction) and
takes a step in that direction. It stops when no node has one. A position within `TOLERANCE` of a node is at that
node. A walk along an edge that ends elsewhere deletes the edge and makes it plan again from where it is: so the
way back over a step that ended short (did not end within `TOLERANCE` of its aim), which may not exist, is kept
until it fails.

`rung="ground"` is the places explorer that counts a direction as tried only by a try that did not extend the known
space: a try that moved forward along its direction and ended with no place ahead of it leaves the direction open
where it was taken, so that a way that yields only a little per step, against a wind, is pushed on, while a wall,
where the try moves nothing forward, still closes it at the first try.

Seeing is counted on the scoring side, by the environment's own `cell`, as for a learner.
"""

import heapq
from collections import deque
from typing import NamedTuple

import jax
import numpy as np

from gcrl.environment import Environment

TOLERANCE = 1e-3  # in units of the step length: a step ending this close to its aim went where it was aimed
NEIGHBOURS = ((1, 0), (0, 1), (-1, 0), (0, -1))  # right, up, left, down: the order ties are broken in
RUNGS = ("grid", "places", "ground")
PLACE = 0.5  # a place's radius, in units of the step length
DIRECTIONS = np.stack([np.cos(np.arange(8) * np.pi / 4), np.sin(np.arange(8) * np.pi / 4)], axis=-1)  # east first


class Explored(NamedTuple):
    seeing: np.ndarray        # C(t) for t = 0 .. steps: the share of F the states s_0 .. s_t have been in
    finished: int | None      # the step at which nothing it could walk to was left, or None
    positions: np.ndarray     # (steps taken + 1, 2): where it was
    actions: np.ndarray       # (steps taken, 2): the action of each step
    marked: np.ndarray | None  # grid: (columns, rows), the cells it has been in by its own reckoning
    tried: np.ndarray | None  # places: (steps taken,), whether a step was the step in an open direction it walked to


class Grid(NamedTuple):
    low: np.ndarray
    length: float
    shape: tuple[int, int]

    def centre(self, cell: tuple[int, int]) -> np.ndarray:
        return self.low + (np.asarray(cell) + 0.5) * self.length

    def contains(self, cell: tuple[int, int], position: np.ndarray) -> bool:
        corner = self.low + np.asarray(cell) * self.length
        margin = TOLERANCE * self.length
        return bool(np.all(position >= corner - margin) and np.all(position <= corner + self.length + margin))

    def cell_of(self, position: np.ndarray) -> tuple[int, int]:
        index = np.clip(np.floor((position - self.low) / self.length).astype(int), 0, np.asarray(self.shape) - 1)
        return int(index[0]), int(index[1])


def grid(environment: Environment) -> Grid:
    low, high = (np.asarray(bound[:2], dtype=np.float64) for bound in
                 (environment.observation_low, environment.observation_high))
    length = float(environment.step_scale)
    columns, rows = (int(np.ceil(size / length - TOLERANCE)) for size in high - low)
    return Grid(low, length, (columns, rows))


def path_to_nearest_unmarked(start: tuple[int, int], marked: np.ndarray,
                             blocked: set[frozenset]) -> list[tuple[int, int]] | None:
    """The cells after `start` on a shortest path to the nearest unmarked cell, or None if none can be reached."""
    before = {start: None}
    queue = deque([start])
    while queue:
        cell = queue.popleft()
        if not marked[cell]:
            path = []
            while cell != start:
                path.append(cell)
                cell = before[cell]
            return path[::-1]
        for dx, dy in NEIGHBOURS:
            neighbour = (cell[0] + dx, cell[1] + dy)
            if (0 <= neighbour[0] < marked.shape[0] and 0 <= neighbour[1] < marked.shape[1]
                    and neighbour not in before and frozenset((cell, neighbour)) not in blocked):
                before[neighbour] = cell
                queue.append(neighbour)
    return None


class Walk:
    """The environment stepped from its own start without resets, with seeing counted on the scoring side."""

    def __init__(self, environment: Environment, key: jax.Array):
        self.environment = environment

        @jax.jit
        def advance(key, state, action):
            key, step_key = jax.random.split(key)
            observation, state, was_reset = environment.step(step_key, state, action)
            return key, observation, state, environment.cell(state), was_reset

        self.advance = advance
        self.key, start_key = jax.random.split(key)
        observation, self.state = environment.reset(start_key)
        self.position = np.asarray(observation[:2], dtype=np.float64)
        self.seen = np.zeros(environment.cells, dtype=bool)
        self.seen[int(environment.cell(self.state))] = True  # a start is drawn from the free space
        self.seeing = [self.seen.mean()]
        self.positions = [self.position]
        self.actions = []

    def step(self, action: np.ndarray) -> np.ndarray:
        """Take one step; the position it ends at."""
        self.key, observation, self.state, cell, was_reset = self.advance(
            self.key, self.state, np.asarray(action, dtype=self.environment.step_scale.dtype))
        observation, cell, was_reset = jax.device_get((observation, cell, was_reset))
        if was_reset:
            raise ValueError("the explorer runs without resets: build the environment with max_steps 0")
        self.position = np.asarray(observation[:2], dtype=np.float64)
        if cell >= 0:
            self.seen[int(cell)] = True
        self.seeing.append(self.seen.mean())
        self.positions.append(self.position)
        self.actions.append(np.asarray(action, dtype=np.float64))
        return self.position

    def explored(self, steps: int, finished: int | None, marked: np.ndarray | None = None,
                 tried: list[bool] | None = None) -> Explored:
        seeing = np.asarray(self.seeing)
        if finished is not None:
            seeing = np.concatenate([seeing, np.full(steps + 1 - len(seeing), seeing[-1])])
        return Explored(seeing, finished, np.asarray(self.positions), np.asarray(self.actions).reshape(-1, 2),
                        marked, None if tried is None else np.asarray(tried, dtype=bool))


def explore(environment: Environment, key: jax.Array, steps: int, rung: str = "grid") -> Explored:
    """Explore from the environment's own start for `steps` steps, or until nothing is left to walk to."""
    if rung == "grid":
        return explore_grid(environment, key, steps)
    if rung in ("places", "ground"):
        return explore_places(environment, key, steps, new_ground=rung == "ground")
    raise ValueError(f"an explorer's rung is one of {', '.join(RUNGS)}, not {rung!r}")


def explore_grid(environment: Environment, key: jax.Array, steps: int) -> Explored:
    """The explorer that knows the grid (module docstring)."""
    cells = grid(environment)
    walk = Walk(environment, key)
    position = walk.position
    marked = np.zeros(cells.shape, dtype=bool)
    blocked: set[frozenset] = set()
    current = cells.cell_of(position)  # a start is drawn inside a cell, not on a side
    marked[current] = True
    path: list[tuple[int, int]] | None = []
    returning = False  # walking back to the centre of `current` after a step turned out of it
    finished = None
    for step in range(1, steps + 1):
        if not path and not returning:
            path = path_to_nearest_unmarked(current, marked, blocked)
            if path is None:
                finished = step - 1
                break
        target = current if returning else path[0]
        aim = cells.centre(target) - position
        action = aim / max(cells.length, float(np.linalg.norm(aim)))
        landed = walk.step(action)
        where_aimed = np.linalg.norm(landed - (position + cells.length * action)) <= TOLERANCE * cells.length
        position = landed
        if returning:
            returning = not cells.contains(current, landed)
        elif not where_aimed:
            blocked.add(frozenset((current, target)))
            path = []
            returning = not cells.contains(current, landed)
        elif not cells.contains(current, landed):  # where it was aimed, so in the target cell
            current = target
            marked[current] = True
            path.pop(0)
    return walk.explored(steps, finished, marked=marked)


class Places:
    """The places explorer's knowledge: the positions it has been at, the steps it took and the open directions."""

    def __init__(self, start: np.ndarray, length: float, steps: int, new_ground: bool = False):
        self.length, self.radius, self.new_ground = length, PLACE * length, new_ground
        self.nodes = np.empty((steps + 1, 2))
        self.count = 0
        self.edges: list[dict[int, tuple[np.ndarray | None, float]]] = []  # per node: node it leads to ->
        # (the action that walks it, None to aim at the node; length)
        self.taken = np.zeros(steps + 1, dtype=np.uint8)  # per node: the directions tried from within half a step
        self.unknown_end = np.zeros(steps + 1, dtype=np.uint8)  # per node: the directions not yet seen to end known
        self.tries = np.empty((steps, 2))  # where each step was taken from ...
        self.directions = np.empty(steps, dtype=np.int64)  # ... and in which direction
        self.fruitful = np.zeros(steps, dtype=bool)  # ... and whether, with `new_ground`, it ended where no place was
        self.steps = 0
        self.node(start)

    def near(self, points: np.ndarray, position: np.ndarray, within: float) -> np.ndarray:
        return np.linalg.norm(points - position, axis=-1) < within

    def node(self, position: np.ndarray) -> int:
        """The node a position is at: one within `TOLERANCE` of it, else a new one."""
        if self.count:
            distances = np.linalg.norm(self.nodes[:self.count] - position, axis=-1)
            nearest = int(np.argmin(distances))
            if distances[nearest] <= TOLERANCE * self.length:
                return nearest
        index = self.count
        self.nodes[index] = position
        self.count += 1
        self.edges.append({})
        counted = self.near(self.tries[:self.steps], position, self.radius) & ~self.fruitful[:self.steps]
        taken = self.directions[:self.steps][counted]
        self.taken[index] = np.bitwise_or.reduce(np.left_shift(1, taken), initial=0)
        self.unknown_end[index] = 0xFF
        if self.new_ground:
            for near in np.flatnonzero(self.near(self.nodes[:index], position, self.radius)):
                self.aim(index, int(near))
                self.aim(int(near), index)
        return index

    def aim(self, start: int, end: int) -> None:
        """Add the edge walked by aiming from node `start` at node `end`, unless it has one."""
        self.edges[start].setdefault(end, (None, float(np.linalg.norm(self.nodes[end] - self.nodes[start]))))

    def known(self, position: np.ndarray) -> bool:
        return bool(np.any(self.near(self.nodes[:self.count], position, self.radius)))

    def extends(self, position: np.ndarray, way: np.ndarray, landed: np.ndarray) -> bool:
        """Whether a try from `position` along the unit vector `way` that ended at `landed` extended the known space:
        it moved forward along `way`, ended where it had not been, and no place it knows lies ahead of where it
        ended, within a place's radius."""
        if float(np.dot(landed - position, way)) <= TOLERANCE * self.length:
            return False
        offsets = self.nodes[:self.count] - landed
        if np.min(np.linalg.norm(offsets, axis=-1)) <= TOLERANCE * self.length:  # where it has been already
            return False
        ahead = (offsets @ way > TOLERANCE * self.length) & (np.linalg.norm(offsets, axis=-1) < self.radius)
        return not bool(np.any(ahead))

    def tried(self, start: int, direction: int, landed: np.ndarray) -> int:
        """Record a step taken from node `start` in `direction`; the node it ended at."""
        position = self.nodes[start]
        fruitful = self.new_ground and self.extends(position, DIRECTIONS[direction], landed)
        self.tries[self.steps], self.directions[self.steps] = position, direction
        self.fruitful[self.steps] = fruitful
        self.steps += 1
        if fruitful:
            self.taken[start] |= np.uint8(1 << direction)
        else:
            self.taken[:self.count][self.near(self.nodes[:self.count], position, self.radius)] |= np.uint8(1 << direction)
        return self.walked(start, DIRECTIONS[direction], landed)

    def walked(self, start: int, action: np.ndarray, landed: np.ndarray) -> int:
        """Record a step taken from node `start` with `action`; the node it ended at."""
        end = self.node(landed)
        if end != start:
            length = float(np.linalg.norm(landed - self.nodes[start]))
            self.edges[start][end] = (action, length)
            self.aim(end, start)
        return end

    def arrived(self, start: int, ahead: list[int], action: np.ndarray, landed: np.ndarray) -> int:
        """With `new_ground`, record a walk from node `start` towards `ahead[0]`, the first of the nodes still ahead on
        its path, that ended at `landed`; the node it ended at: the last node ahead it ended within a place of, else
        the nearest node within a place, else a new one. Unless that is `ahead[0]` or `start`, the walk is kept as an
        edge from `start` walked by `action`, in place of one walked by aiming."""
        distances = np.linalg.norm(self.nodes[:self.count] - landed, axis=-1)
        within = [node for node in ahead if distances[node] < self.radius]
        if within:
            end = within[-1]
        elif distances.min() < self.radius:
            end = int(np.argmin(distances))
        else:
            end = self.node(landed)
        if end not in (start, ahead[0]) and self.edges[start].get(end, (None,))[0] is None:
            self.edges[start][end] = (action, float(np.linalg.norm(self.nodes[end] - self.nodes[start])))
            self.aim(end, start)
        return end

    def failed(self, start: int, end: int) -> None:
        """A walk along the edge from `start` to `end` ended elsewhere."""
        self.edges[start].pop(end, None)

    def open_direction(self, node: int) -> int | None:
        """The first open direction at a node whose aimed end is not known, or None."""
        for direction in range(8):
            bit = 1 << direction
            if self.taken[node] & bit or not self.unknown_end[node] & bit:
                continue
            if self.known(self.nodes[node] + self.length * DIRECTIONS[direction]):
                self.unknown_end[node] &= np.uint8(~bit & 0xFF)  # the known space only grows
                continue
            return direction
        return None

    def plan(self, start: int) -> tuple[list[int], int] | None:
        """The nodes after `start` on a shortest path to the nearest node with an open direction whose aimed end
        is not known, and that direction; None if no node has one."""
        distance = {start: 0.0}
        before: dict[int, int] = {}
        queue = [(0.0, start)]
        done = set()
        while queue:
            reached, node = heapq.heappop(queue)
            if node in done:
                continue
            done.add(node)
            direction = self.open_direction(node)
            if direction is not None:
                path = []
                while node != start:
                    path.append(node)
                    node = before[node]
                return path[::-1], direction
            for neighbour, (_, length) in self.edges[node].items():
                if neighbour not in done and reached + length < distance.get(neighbour, np.inf):
                    distance[neighbour] = reached + length
                    before[neighbour] = node
                    heapq.heappush(queue, (reached + length, neighbour))
        return None


def explore_places(environment: Environment, key: jax.Array, steps: int, new_ground: bool = False) -> Explored:
    """The explorer that knows neither the grid nor F (module docstring); with `new_ground` a try that ended where no
    place was leaves its direction open."""
    walk = Walk(environment, key)
    places = Places(walk.position, float(environment.step_scale), steps, new_ground)
    current = 0
    path: list[int] = []  # the nodes still to walk to
    direction = None  # the direction to try at the path's end
    tried = []
    finished = None
    for step in range(1, steps + 1):
        if not path and direction is None:
            found = places.plan(current)
            if found is None:
                finished = step - 1
                break
            path, direction = found
        if path:
            expected = path.pop(0)
            action, _ = places.edges[current][expected]
            if action is None:
                aim = places.nodes[expected] - walk.position
                action = aim / max(places.length, float(np.linalg.norm(aim)))
            landed = walk.step(action)
            tried.append(False)
            if places.new_ground:
                previous, current = current, places.arrived(current, [expected] + path, action, landed)
                if current in path:
                    del path[:path.index(current) + 1]
                    continue
            else:
                previous, current = current, places.walked(current, action, landed)
            if current != expected:
                places.failed(previous, expected)
                path, direction = [], None
        else:
            landed = walk.step(DIRECTIONS[direction])
            tried.append(True)
            current = places.tried(current, direction, landed)
            direction = None
    return walk.explored(steps, finished, tried=tried)


def steps_to(seeing: np.ndarray, level: float) -> int | None:
    """The first step at which seeing is at least `level`, or None."""
    reached = np.flatnonzero(seeing >= level)
    return int(reached[0]) if reached.size else None
