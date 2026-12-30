"""The sled after a move that was not taken: what a Stop, and what a Disable and an Enable, do to bit 12 of its status word."""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from machine import Machine, say
m, S = Machine(), 'Sled'
def tell(when):
    status, control = m.object(11, 0x6041), m.object(11, 0x6040)
    say(when, m.state(S), f'status={status:#x} bit12={status >> 12 & 1} control={control:#x}', 'homed', m.value('Sled.referenced'))
tell('now')
m.axis(S, 'stop'); time.sleep(.5); tell('after a stop')
m.axis(S, 'disable'); time.sleep(.5); tell('disabled')
m.axis(S, 'enable'); time.sleep(.5); tell('enabled')
