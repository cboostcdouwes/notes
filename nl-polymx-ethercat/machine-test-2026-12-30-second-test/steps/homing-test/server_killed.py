"""The lights on a slow way up while the server is killed from another shell; tells the last height before it."""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from machine import Machine, say
m, L = Machine(), 'LightLift'
if m.state(L) == 'error': m.axis(L, 'reset_fault'); time.sleep(.5)
if m.state(L) == 'disabled': m.axis(L, 'enable'); time.sleep(.5)
if m.state(L) == 'not_homed': m.axis(L, 'home'); time.sleep(.3); m.wait(L, ['idle'], 90)
say(m.state(L), m.value('Light1.position')); m.axis(L, {'move_to': {'position': 60000}}); time.sleep(3)
say(m.state(L), 'at', m.value('Light1.position'), 'at', m.value('Light1.speed'), 'um/s: kill the server now')
