"""Homes the sled and moves it to 5 mm for so many seconds. Each homing uses the next of the driver's four orders of Halt, bit 4 and the mode; the recording tells which. A move that is not taken is counted and cleared."""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from machine import Machine, say
m, S, seconds = Machine(), 'Sled', float(sys.argv[1]) if len(sys.argv) > 1 else 58
assert (m.closed() and m.value('FlipperAtUp') or 'SIM' in os.environ) and m.value('Supervision.alive'), 'not ready'
def powered():
    if m.state(S) != 'disabled' and m.value('Sled.command_not_taken') is not True: return True
    if m.state(S) != 'disabled': m.axis(S, 'disable'); time.sleep(.3)
    m.axis(S, 'enable'); time.sleep(.3)
    return True
m.give(('Sled.move_speed', {'decimal': 100}))
began, taken, stuck = time.time(), 0, 0
while time.time() - began < seconds and powered():
    if m.give((S, {'axis_command': 'home'})).get('outcome') != 'applied': say('home refused'); break
    time.sleep(.1)
    if not m.wait(S, ['idle'], 40): break
    if m.give((S, {'axis_command': {'move_to': {'position': 5}}})).get('outcome') != 'applied': say('move refused'); break
    time.sleep(.1)
    if m.wait(S, ['idle'], 6): taken += 1
    else:
        stuck += 1; say('not taken, round', taken + stuck, f'status={m.object(11, 0x6041):#x}')
say('taken', taken, 'not taken', stuck, 'in', round(time.time() - began), 's')
