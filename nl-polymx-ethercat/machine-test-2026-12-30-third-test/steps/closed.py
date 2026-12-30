"""Ends once the safety circuit is closed and has stayed so for 5 s."""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from machine import Machine, say
machine, since, end = Machine(), None, time.time() + 900
while time.time() < end:
    since = (since or time.time()) if machine.closed() else None
    if since and time.time() - since > 5: say("the safety circuit is closed"); sys.exit(0)
    time.sleep(.2)
say("not closed"); sys.exit(1)
