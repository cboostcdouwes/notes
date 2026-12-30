"""The light lift: out of the fault of the open circuit, home, moves, a stop on the way up and one on the way down."""
import os, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from machine import Machine, say
m, L = Machine(), 'LightLift'
where = lambda: (m.state(L), [m.state(f'Light{n}') for n in (1, 2)], 'um', *[round(m.value(f'Light{n}.position') or 0) for n in (1, 2)], 'um/s', *[round(m.value(f'Light{n}.speed') or 0) for n in (1, 2)])
assert m.closed(), 'not closed'
if m.state(L) == 'error': m.axis(L, 'reset_fault'); time.sleep(.5); m.wait(L, ['disabled', 'not_homed'], 5)
say(*where()); m.axis(L, 'enable')
if not m.wait(L, ['not_homed', 'idle'], 10): sys.exit(1)
start = time.time(); m.axis(L, 'home'); time.sleep(.2)
if not m.wait(L, ['idle'], 90): sys.exit(1)
say('homed in', round(time.time() - start, 1), 's', *where())
def stopped(to, after):
    m.axis(L, {'move_to': {'position': to}}); time.sleep(after); say(*where())
    at, began = m.value('Light1.position'), time.time(); m.axis(L, 'stop')
    while time.time() - began < 6 and m.state(L) == 'moving': time.sleep(.02)
    say('stopped in', round(time.time() - began, 2), 's over', round(m.value('Light1.position') - at), 'um', *where()); time.sleep(1); say('a second later', *where())
stopped(60000, 5); stopped(0, 3)
start = time.time(); m.axis(L, {'move_to': {'position': 40000}}); m.ends(L, 40); say('at 40 mm in', round(time.time() - start, 1), 's', *where())
m.axis(L, {'move_to': {'position': 0}}); m.ends(L, 40); say('end', *where())
