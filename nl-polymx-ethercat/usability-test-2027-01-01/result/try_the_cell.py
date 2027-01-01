"""A program for the cell, on the served simulated machine: what MACHINE.md asks, over gRPC."""
import sys, threading, time
from ethercat_machine import Rejected, axis, connect
addr=sys.argv[1]
m=connect(addr); m.__enter__()
stop=threading.Event(); beating=threading.Event(); beating.set()
def beat():
    level=False
    while not stop.is_set():
        if beating.is_set():
            level=not level; m.set("Supervision.heartbeat",level)
        time.sleep(0.05)
t=threading.Thread(target=beat); t.start()
def refused(f):
    try: f()
    except Rejected as r: return f"{r.function_block or r.reason or r.axis}: {r}"
    raise AssertionError("not refused")
v=lambda n: m.read(n)[n].value
def wait(f,s=90):
    end=time.time()+s
    while not f():
        assert time.time()<end, "timeout"; time.sleep(0.02)
try:
    print("simulated", m.description.simulated, "may command", m.may_command)
    wait(lambda: v("bus.control_loss")==0); time.sleep(.2)
    print("lower, no reference:", refused(lambda: m.set("FlipperDown",True)))
    m.set("Sled",axis("enable")); wait(lambda: v("Sled")=="not_homed"); m.set("Sled",axis("home")); wait(lambda: v("Sled")=="idle")
    m.set("LightLift",axis("enable")); wait(lambda: v("LightLift")=="not_homed"); m.set("LightLift",axis("home")); wait(lambda: v("LightLift")=="idle")
    m.set("LightLift",axis("move_to",position=10000.0)); 
    m.set("Sled",axis("move_to",position=1206.0))
    print("lower, sled moves:", refused(lambda: m.set("FlipperDown",True)))
    wait(lambda: v("Sled")=="idle"); m.set("FlipperDown",True); wait(lambda: v("FlipperAtDown"),3)
    print("move, flipper down:", refused(lambda: m.set("Sled",axis("move_to",position=600.0))))
    print("up while down:", refused(lambda: m.set("FlipperUp",True)))
    m.command([("FlipperDown",False),("FlipperUp",True)]); wait(lambda: v("FlipperAtUp"),3)
    m.command([("SledProfile.at_1",900.0),("SledProfile.speed_1",100.0),("SledProfile.at_2",750.0),("SledProfile.speed_2",600.0),("SledProfile.count",2),("Sled",axis("move_to",position=600.0))])
    seen=[]
    while v("Sled")=="moving": seen.append((v("Sled.position"),v("Sled.speed"))); time.sleep(.005)
    near=min(seen,key=lambda s:abs(s[0]-790)); print("speed between the changes:",near)
    m.set("FlipperUp",False)
    print("lower at 600:", refused(lambda: m.set("FlipperDown",True)))
    wait(lambda: v("LightLift")=="idle"); print("lift", v("LightLift.position"), "lights", v("Light1.position"), v("Light2.position"))
    m.command([("SledVacuum",True),("Red",True),("SafetyEthercatSafe",True),("BarcodeLaser",True)]); m.set("Sled",axis("move_to",position=5.0))
    beating.clear(); wait(lambda: not v("Supervision.alive"),2); wait(lambda: v("Sled")=="idle",2)
    print("quiet:", {n:v(n) for n in ("SledVacuum","Red","SafetyEthercatSafe","BarcodeLaser","FlipperUp","Sled.position")})
    print("refused:", refused(lambda: m.set("LightLift",axis("move_to",position=5.0)))); m.set("Yellow",True)
    beating.set(); time.sleep(.2); m.set("Sled",axis("move_to",position=700.0)); m.set("SledFlipperProtection.bypass",True)
    wait(lambda: v("Sled")=="idle"); print("protection off:", v("Sled.flipper_protection_off"), "max cycle us", v("bus.cycle_longest"), "overruns", v("bus.overruns"))
    if len(sys.argv)>2: time.sleep(float(sys.argv[2]))
finally:
    stop.set(); t.join()
