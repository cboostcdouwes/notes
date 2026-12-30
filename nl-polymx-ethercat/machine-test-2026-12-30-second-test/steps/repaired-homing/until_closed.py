"""Ends once the safety circuit has been closed for a minute."""
import sys, time; sys.path.insert(0,".")
from machine import Machine, say
m=Machine(); end=time.time()+3300; since=None
while time.time()<end:
    since = (since or time.time()) if m.closed() else None
    if since and time.time()-since>60: say("closed for a minute"); break
    time.sleep(.2)
else: say("not closed")
