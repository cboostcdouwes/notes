import sys
import jax, numpy as np
import gcrl
from gcrl.environment import world
from gcrl.explorer import explore, Places, DIRECTIONS
import gcrl.explorer as ex

env = world("headwind", 0.5, 0)
seed = int(sys.argv[1]) if len(sys.argv) > 1 else 0
captured = {}
orig_plan = Places.plan
def plan(self, start):
    r = orig_plan(self, start)
    captured['p'] = self; captured['start'] = start
    return r
Places.plan = plan
e = explore(env, jax.random.PRNGKey(seed), 20000, "ground")
p = captured['p']
print("finished", e.finished, "nodes", p.count, "steps", p.steps, "C", e.seeing[-1])
pos = e.positions
print("x range", pos[:,0].min(), pos[:,0].max(), "y range", pos[:,1].min(), pos[:,1].max())
# reachable from current
start = captured['start']
seen = {start}; stack=[start]
while stack:
    n = stack.pop()
    for m in p.edges[n]:
        if m not in seen: seen.add(m); stack.append(m)
print("reachable", len(seen), "of", p.count)
# nodes with open directions (taken bit unset)
openn = [(i, [d for d in range(8) if not p.taken[i] & (1<<d)]) for i in range(p.count)]
withopen = [(i,d) for i,d in openn if d]
print("nodes with untaken dirs", len(withopen))
unk = [(i,d) for i,d in withopen if any(not p.known(p.nodes[i]+p.length*DIRECTIONS[k]) for k in d)]
print("nodes with untaken dir to unknown end", len(unk), [ (i, p.nodes[i].round(2), i in seen) for i,_ in unk[:10]])
print("current pos", p.nodes[start], "edges out", {k:(None if v[0] is None else 'a', round(v[1],3)) for k,v in p.edges[start].items()})
print("last positions", pos[-8:].round(3))
