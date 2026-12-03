"""Drive the operator traffic light from the safety function blocks, ignoring the door.

red    : any block ERROR, SAFE or STOP
yellow : any block START or RESET, or no current data
green  : every block RUN
The lit lamp blinks at 1 Hz while SafetyRestartPossible is true.

Run from the repo's client directory, against a running grpc-server:

    cd nl-polymx-ethercat/client
    .venv/bin/python ~/Cboost/Notes/nl-polymx-ethercat/safety_traffic_light.py [host:port]

The target defaults to polymx-qc:50051. While running, this owns Red, Yellow and Green, so
the debug panel cannot set them. Stop with Ctrl+C or SIGTERM; both switch the lamps off.
To stop it from a script, kill the python PID (`pkill -f` also matches the shell that ran it).
"""
import signal
import sys
import threading
import time

from ethercat_client import EthercatClient
from ethercat_client.safety_types import BlockState

LAMPS = ("Red", "Yellow", "Green")
IGNORED_BLOCKS = {"FB_Door"}
BLINK_HALF_PERIOD_S = 0.5


def colour(blocks) -> str:
    if not blocks.current:
        return "Yellow"
    states = {b.state for b in blocks.blocks if b.name not in IGNORED_BLOCKS}
    if states & {BlockState.ERROR, BlockState.SAFE, BlockState.STOP}:
        return "Red"
    if states == {BlockState.RUN}:
        return "Green"
    return "Yellow"


def log(msg: str) -> None:
    print(f"{time.strftime('%H:%M:%S')} {msg}", flush=True)


def main(target: str) -> None:
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(0))
    state = {"colour": "Yellow", "restart_possible": False, "error": None}

    with EthercatClient(target, connect_timeout=2.0) as client:
        def follow_blocks():
            try:
                for blocks in client.get_safety_blocks_stream():
                    lit = colour(blocks)
                    if lit != state["colour"]:
                        summary = ", ".join(
                            f"{b.name}={getattr(b.state, 'name', b.state)}" for b in blocks.blocks)
                        log(f"{lit:6} {summary}")
                    state["colour"] = lit
            except Exception as e:
                state["error"] = e

        def follow_restart():
            try:
                for possible in client.watch_signal("SafetyRestartPossible"):
                    log(f"restart possible: {possible}")
                    state["restart_possible"] = possible
            except Exception as e:
                state["error"] = e

        for target_fn in (follow_blocks, follow_restart):
            threading.Thread(target=target_fn, daemon=True).start()

        shown = None
        phase_on = True
        try:
            while state["error"] is None:
                lit = state["colour"] if (phase_on or not state["restart_possible"]) else None
                if lit != shown:
                    for lamp in LAMPS:
                        client.set_signal(lamp, lamp == lit)
                    shown = lit
                phase_on = not phase_on
                time.sleep(BLINK_HALF_PERIOD_S)
            raise state["error"]
        finally:
            for lamp in LAMPS:
                client.set_signal(lamp, False)


if __name__ == "__main__":
    main(sys.argv[1] if len(sys.argv) > 1 else "polymx-qc:50051")
