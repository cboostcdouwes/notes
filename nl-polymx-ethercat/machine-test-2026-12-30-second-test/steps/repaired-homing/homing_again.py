"""As homing_orders.py, but a move that is not taken is followed by the next homing at once, without switching the stage off: the recording tells whether bit 12 falls when the drive is back in homing mode."""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from machine import Machine, say
m, S, seconds = Machine(), 'Sled', float(sys.argv[1])
assert (m.closed() and m.value('FlipperAtUp') or 'SIM' in os.environ) and m.value('Supervision.alive'), 'not ready'
began, taken, stuck = time.time(), 0, 0
while time.time() - began < seconds:
    if m.give((S, {'axis_command': 'home'})).get('outcome') != 'applied': say('home refused'); break
    time.sleep(.1)
    if not m.wait(S, ['idle'], 40): break
    if m.give((S, {'axis_command': {'move_to': {'position': 5}}})).get('outcome') != 'applied': say('move refused'); break
    time.sleep(.1)
    if m.wait(S, ['idle'], 6): taken += 1
    else: stuck += 1; say('not taken, round', taken + stuck)
say('taken', taken, 'not taken', stuck, 'in', round(time.time() - began), 's')
