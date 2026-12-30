"""Toggles Supervision.heartbeat for at most two hours, while the file `beating` is there, and switches SafetyEthercatSafe on once."""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from machine import Machine, say
here = os.path.join(os.path.dirname(os.path.abspath(__file__)), 'beating')
open(here, 'w').close()
machine, level, end, longest, last, beats = Machine(), False, time.time() + 7200, 0, None, 0
say('beats')
while os.path.exists(here) and time.time() < end:
    level = not level
    try: answer = machine.give(('Supervision.heartbeat', {'digital': level}))
    except Exception as error: say('no answer:', error); time.sleep(1); beats = 0; last = None; continue
    now = time.time()
    if last and now - last > max(longest, .1): longest = now - last; say('longest pause', round(longest, 3))
    last, beats = now, beats + 1
    if answer.get('outcome') != 'applied': say(answer); time.sleep(.5); beats = 0
    if beats == 10: say('SafetyEthercatSafe', machine.give(('SafetyEthercatSafe', {'digital': True})).get('outcome'))
    time.sleep(.05)
say('stopped')
