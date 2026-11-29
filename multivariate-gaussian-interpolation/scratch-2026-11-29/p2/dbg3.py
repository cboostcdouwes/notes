import sys
import jax, numpy as np
import gcrl
from gcrl.environment import world
from gcrl.explorer import explore, Places, DIRECTIONS
log = []
op = Places.plan
def plan(self, start):
    r = op(self, start)
    if r is not None:
        path, d = r
        t = path[-1] if path else start
        log.append((self.steps, tuple(self.nodes[start].round(2)), tuple(self.nodes[t].round(2)), d, len(path), self.count))
    return r
Places.plan = plan
of = Places.failed
fails = []
def failed(self, s, e):
    fails.append((tuple(self.nodes[s].round(2)), tuple(self.nodes[e].round(2))))
    return of(self, s, e)
Places.failed = failed
env = world("headwind", 0.5, 0)
e = explore(env, jax.random.PRNGKey(int(sys.argv[1])), int(sys.argv[2]), "ground")
print("plans", len(log), "fails", len(fails))
for row in log[-15:]: print(row)
for row in fails[-10:]: print(row)
