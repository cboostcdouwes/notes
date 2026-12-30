"""Homes the lights from 40 mm once and then from 3 mm again and again, for the times and for how well the references repeat; the recording has the rest."""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from machine import Machine, say
m, L, seconds = Machine(), 'LightLift', float(sys.argv[1])
assert m.closed() and m.value('Supervision.alive'), 'not ready'
def home(start):
    began = time.time()
    if not m.axis(L, 'home'): sys.exit(1)
    time.sleep(.1); done = {}
    while len(done) < 3 and time.time() - began < 40:
        for one in ('Light1', 'Light2', L):
            if one not in done and m.state(one) == 'idle': done[one] = round(time.time() - began, 2)
            if m.state(one) in ('error', 'not_homed'): say('!', one, m.state(one)); sys.exit(1)
        time.sleep(.005)
    say('homed from', start, 'um:', done, 'stand at', m.value('Light1.position'), m.value('Light2.position'))
def move(to):
    if not m.axis(L, {'move_to': {'position': to}}): sys.exit(1)
    time.sleep(.1)
    if not m.wait(L, ['idle'], 20): sys.exit(1)
if m.state(L) == 'error': m.axis(L, 'reset_fault'); time.sleep(.7)
if m.state(L) == 'disabled': m.axis(L, 'enable'); time.sleep(.5)
began = time.time()
home('unknown')
for start in (40000,) + (3000,) * 99:
    if time.time() - began > seconds: break
    move(start); home(start)
say('ready')
