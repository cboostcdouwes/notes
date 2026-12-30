"""Ends the heartbeat while the sled moves slowly, and tells what the machine does."""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from machine import Machine, say
m = Machine()
assert m.closed() and m.state('Sled') == 'idle' and m.value('FlipperAtUp'), 'not ready'
m.give(('Sled.move_speed', {'decimal': 100000})); m.axis('Sled', {'move_to': {'position': 1000000}}); time.sleep(2)
os.remove(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'beating')); began, last = time.time(), None
while time.time() - began < 3:
    now = (m.state('Sled'), m.value('Supervision.alive'), m.value('SafetyEthercatSafe'), m.closed())
    if now != last: say(round(time.time() - began, 3), 'sled, alive, ethercat safe, closed:', *now, round(m.value('Sled.position')), 'um', round(m.value('Sled.speed') or 0), 'um/s'); last = now
    time.sleep(.005)
say('stands at', m.value('Sled.position'))
