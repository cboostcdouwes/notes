"""A move stopped half way, then a homing: four times, one for each of the driver's orders. The recording tells whether the old move goes on for a moment."""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from machine import Machine, say
m, S = Machine(), 'Sled'
assert (m.closed() and m.value('FlipperAtUp') or 'SIM' in os.environ) and m.value('Supervision.alive'), 'not ready'
m.give(('Sled.move_speed', {'decimal': 50}))
for turn in range(4):
    m.axis(S, {'move_to': {'position': 200}}); time.sleep(.8); m.axis(S, 'stop'); time.sleep(.6)
    say('stopped at', round(m.value('Sled.position'), 1)); m.axis(S, 'home'); time.sleep(.2)
    if not m.wait(S, ['idle'], 30): sys.exit(1)
    time.sleep(.5); say('homed, stands at', round(m.value('Sled.position'), 3), m.state(S))
