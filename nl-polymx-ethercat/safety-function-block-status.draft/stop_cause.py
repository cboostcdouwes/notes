"""Draft stress test: the spec's stop-cause order run against the draft Safety.Stop record only."""
import sys
sys.path.insert(0, sys.argv[1])
import safety_pb2 as s

ESTOPS = {"FB_EStop_S11": ("saf_estop1_ok", "-S11"), "FB_EStop_S12": ("saf_estop2_ok", "-S12"),
          "FB_EStop_S15": ("saf_estop3_ok", "-S15"), "FB_EStop_S16": ("saf_estop4_ok", "-S16")}
NAMES = list(ESTOPS) + ["FB_EStop_Robot", "FB_LightCurtain", "FB_Door"]
FAULTS = ["saf_estop1_fault", "saf_estop2_fault", "saf_estop3_fault", "saf_estop4_fault",
          "saf_robot_estop_fault", "saf_lc_fault", "saf_dv_fault"]

def cause(stop):
    blocks = {b.name: b for b in stop.at_edge.blocks}
    bits = stop.signals
    if all(b.state == s.UNDEFINED for b in blocks.values()):
        return "safety PLC offline"                                      # step 6, inferred
    for b in blocks.values():
        if b.state == s.ERROR:
            return f"fault on {b.name} (diag {b.diag:#06x})"            # step 1
    for f in FAULTS:
        if bits.get(f):
            return f"fault on {f}"
    for name, (bit, tag) in ESTOPS.items():
        if not bits.get(bit, False) or blocks[name].state == s.SAFE:
            return f"E-stop {tag} pressed"                              # step 2
    if not bits.get("saf_robot_estop_ok", False) or blocks["FB_EStop_Robot"].state == s.SAFE:
        return "robot E-stop"                                           # step 3
    if not bits.get("saf_lc_clear", False) or blocks["FB_LightCurtain"].state in (s.SAFE, s.START):
        return "light curtain interrupted"                              # step 4
    if bits.get("saf_dv_fault") or bits.get("saf_dv_test_failed"):
        return "dump valve"                                             # step 5
    return "unknown"

def stop(states, ok=(), on=(), diag=None):
    base = {n: s.RUN for n in NAMES}; base["FB_Door"] = s.SAFE  # door not wired, stays SAFE
    base.update(states)
    blocks = [s.Block(name=n, state=base[n], diag=(diag or {}).get(n, 0)) for n in NAMES]
    healthy = {b: True for b, _ in ESTOPS.values()} | {"saf_robot_estop_ok": True, "saf_lc_clear": True}
    sig = {k: v for k, v in healthy.items() if k not in ok} | {k: False for k in ok} | {k: True for k in on}
    return s.Stop(sequence=1, at_edge=s.Blocks(cycle=1234, blocks=blocks), signals=sig)

cases = {
  "E-stop S12 pressed": stop({"FB_EStop_S12": s.SAFE}, ok=["saf_estop2_ok"]),
  "S12 pressed and released before the client read": stop({"FB_EStop_S12": s.SAFE}, ok=["saf_estop2_ok"]),
  "light curtain, 1 cycle": stop({"FB_LightCurtain": s.SAFE}, ok=["saf_lc_clear"]),
  "channel disagreement S15": stop({"FB_EStop_S15": s.ERROR}, on=["saf_estop3_fault"], diag={"FB_EStop_S15": 1}),
  "EK1960 dropped off the bus": s.Stop(sequence=2, at_edge=s.Blocks(cycle=99, blocks=[s.Block(name=n) for n in NAMES])),
}
for name, st in cases.items():
    print(f"{name:50s} -> {cause(st)}   ({st.ByteSize()} bytes)")
