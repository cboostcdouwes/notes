"""Toggles Supervision.heartbeat for at most an hour, while the file `beating` is there."""
import os, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from machine import Machine, say
here = os.path.join(os.path.dirname(os.path.abspath(__file__)), 'beating')
open(here, 'w').close()
machine, level, end, longest, last = Machine(), False, time.time() + 3600, 0, None
say('beats')
while os.path.exists(here) and time.time() < end:
    level = not level
    answer = machine.give(('Supervision.heartbeat', {'digital': level}))
    now = time.time()
    if last and now - last > max(longest, .1): longest = now - last; say('longest pause', round(longest, 3))
    last = now
    if answer.get('outcome') != 'applied': say(answer)
    time.sleep(.05)
say('stopped')
