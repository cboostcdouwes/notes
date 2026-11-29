"""Add `shortfall_on_record` to every evaluation run of the human sessions, from its positions, after checking that
the stored shortfall and J^reach come out again. With --write the session files are rewritten; otherwise only the
person's level (the mean of the last block over layouts 04 to 12) is printed under both scores."""
import json
import sys
from pathlib import Path

import jax
import jax.numpy as jnp
import numpy as np

from gcrl.environment import maze_params
from gcrl_maze import evaluation

RESULTS = Path(sys.argv[1])
write = "--write" in sys.argv


@jax.jit
def old_reach(params, start, goal, positions, reach):
    before, after = evaluation._distances_around_steps(params.maze, start, goal, positions)
    played = after - jnp.maximum(before - params.step_length, 0.0)
    return jnp.mean(jnp.where(jnp.cumsum(before <= reach) > 0, 0.0, played))


plain, on_record = jax.jit(evaluation.shortfall), jax.jit(evaluation.shortfall_on_record)
last_block = {}
worst = 0.0
for path in sorted(RESULTS.glob("layout-*_*.json")):
    text = path.read_text()
    ending = "\n" if text.endswith("\n") else ""
    session = json.loads(text)
    config = session["config"]
    k = config["substeps"]
    base = maze_params(config["layout"], config["step_length"], config["max_steps"])
    params = base._replace(step_length=base.step_length / k, max_steps=base.max_steps * k)
    reach = base.step_length
    for run in session["runs"]:
        args = (params, jnp.asarray(run["start"], jnp.float32), jnp.asarray(run["goal"], jnp.float32),
                jnp.asarray(run["positions"], jnp.float32))
        again = (k * float(plain(*args)), k * float(old_reach(*args, reach)))
        worst = max(worst, abs(again[0] - run["shortfall"]), abs(again[1] - run["shortfall_perfect_last_step"]))
        run["shortfall_on_record"] = k * float(on_record(*args, reach))
    blocks = sorted({run["block"] for run in session["runs"]})
    last = [run for run in session["runs"] if run["block"] == blocks[-1]]
    condition = "hidden" if config["hide_walls"] else "walls"
    last_block[(config["layout"], condition)] = (np.mean([r["shortfall_perfect_last_step"] for r in last]),
                                                 np.mean([r["shortfall_on_record"] for r in last]))
    if write:
        path.write_text(json.dumps(session) + ending)
print("largest difference from the stored scores", worst)
for condition in ("hidden", "walls"):
    rows = [v for (layout, c), v in last_block.items() if c == condition and "04" <= layout[-2:] <= "12"]
    print(condition, len(rows), "J^reach %.4f  J^record %.4f" % tuple(np.mean(rows, axis=0)))
both = [v for (layout, c), v in last_block.items() if "04" <= layout[-2:] <= "12"]
print("both", len(both), "J^reach %.4f  J^record %.4f" % tuple(np.mean(both, axis=0)))
