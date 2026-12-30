"""Test 4: 0.0.5's own Python client commands the new server on the machine. argv: the client's directory, the server's address.
The heartbeat of heartbeat.py holds the safety circuit closed; this client leaves SafetyEthercatSafe alone and does not move the flipper."""
import os, subprocess, sys, time
sys.path.insert(0, sys.argv[1])
from ethercat_client import *
A = sys.argv[2]; bad = 0
def say(*a): print(time.strftime("%H:%M:%S", time.gmtime()), *a, flush=True)
if sys.argv[3:] == ["ends in a move"]:
    c = EthercatClient(A); c.move(1000, 100, 1000); time.sleep(2); print(c.get_sled_state().position_mm, flush=True); os._exit(9)
def check(name, f):
    global bad
    t = time.monotonic()
    try: r = f(); ok = r is not False
    except Exception as e: r = repr(e)[:300]; ok = False
    bad += not ok; say(f"{'ok  ' if ok else 'FAIL'} {name} ({(time.monotonic()-t)*1000:.0f} ms): {str(r)[:200]}")
    if not ok and name.startswith("!"): sys.exit("a step the next ones need failed")
def until(f, s=20):
    end = time.monotonic() + s
    while time.monotonic() < end:
        if f(): return True
        time.sleep(.01)
    return False
at = lambda: c.get_sled_state().position_mm
def outputs():
    for n in ("Red", "Yellow", "Green", "StartButtonLight", "ResetButtonLight", "VisionLightTopEnable", "VisionLightSideEnable", "SledVacuum", "FlipperVacuum"):
        was = c.get_signal(n); c.set_signal(n, True); assert c.get_signal(n) is True, n; time.sleep(.4); c.set_signal(n, was); assert c.get_signal(n) == was, n
    return True
def lamps():
    for a in AnalogOutput: was = c.get_analog_output(a); c.set_analog_output(a, 200); assert c.get_analog_output(a) == 200; time.sleep(.4); c.set_analog_output(a, was)
    return True
def held():
    c.move(900, 300, 1000); time.sleep(1); c.hold(); ok = until(lambda: c.get_sled_state().held and c.get_sled_state().state == SledState.IDLE, 3); s = c.get_sled_state(); c.resume(); c.wait_for_sled_idle(); return ok and at() == 900 and s
def stopped():
    c.move(100, 300, 1000); time.sleep(1); b = at(); c.stop(); c.wait_for_sled_idle(); return f"at {b}, stands at {at()} mm"
def lift_stop():
    c.move_light_lift(30000); time.sleep(2); c.stop_light_lift(); c.wait_for_light_lift_idle(); return c.get_light_lift_state()
def ends():
    """Another process of the client is ended without a goodbye while its sled moves: nothing below the 0.0.5 layer is told, so the move goes on to its end."""
    p = subprocess.run([sys.executable, __file__, sys.argv[1], A, "ends in a move"], capture_output=True, text=True); t = time.monotonic(); seen = []
    while time.monotonic() - t < 11: s = c.get_sled_state(); seen.append((time.monotonic() - t, s.position_mm, s.speed_mm_s)); time.sleep(.02)
    still = next((x for x in seen if x[2] == 0), None); say("  ended at", p.stdout.strip(), "mm", p.stderr.strip()[-200:], "| first seen standing:", still, "| 11 s later:", seen[-1])
    return seen[-1][2] == 0 and seen[-1][1] == 1000
with EthercatClient(A, connect_timeout=3.0) as c:
    check("hello", c.hello); check("outputs", outputs); check("lamps", lamps)
    check("! sled home", lambda: (c.stop(), c.home(), c.wait_for_sled_idle(), c.get_sled_state())[3])
    check("! sled to 300", lambda: (c.move(300, 200, 1000), c.wait_for_sled_idle(), at())[2] == 300)
    check("hold and resume", held); check("stop", stopped)
    check("! sled to 100", lambda: (c.move(100, 300, 1000), c.wait_for_sled_idle(), at())[2] == 100)
    check("speed changes", lambda: (c.move_profile(700, 300, 1000, [(300, 100), (500, 300)]), c.wait_for_sled_idle(), at())[2] == 700)
    check("lift home", lambda: (c.home_light_lift(), c.wait_for_light_lift_idle(), c.get_light_lift_state())[2])
    check("lift to 10 mm", lambda: (c.move_light_lift(10000), c.wait_for_light_lift_idle(), c.get_light_lift_state())[2])
    check("lift stop", lift_stop)
    check("sled back", lambda: (c.move(100, 300, 1000), c.wait_for_sled_idle(), at())[2] == 100)
    check("session ends in a move", ends)
    check("the next session commands", lambda: (c.move(5, 200, 1000), c.wait_for_sled_idle(), at())[2] == 5)
    check("supervision", lambda: c.supervision)
say("failed:", bad)
