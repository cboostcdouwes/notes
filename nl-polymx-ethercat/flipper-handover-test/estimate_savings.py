#!/usr/bin/env python3
"""Estimate what events and in-server steps save at each EtherCAT reaction of a plate's cycle.

A calculation, not a measurement: python3 estimate_savings.py
Sites and their code: ../flipper-handover-performance-test.md, second appendix; ideas: its third.
SITES keep every fixed wait. IDEAS change one, and count only what comes on top of SITES.
"""
import json
import math
import random
import statistics
from pathlib import Path
from types import SimpleNamespace

HERE = Path(__file__).parent
S = SimpleNamespace(**json.loads((HERE / "settings.json").read_text()))
DELAYS = json.loads((HERE / "ros-delays/delays.json").read_text())
RUNS = 20000
# Assumed: one gRPC call on the machine's own PC (1.74 ms median was measured over the LAN), the server's cycle.
RPC = 0.001
CYCLE = 0.010
# Robot node and driver, from their code: the vacuum switch timer and gate poll, the driver's signal poll,
# the poll between two release reads, the sled's outbound poll, the laser distance sensors' poll.
SWITCH_PERIOD = 0.02
DRIVER_POLL = 0.02
RELEASE_POLL = 0.05
OUTBOUND_POLL = 0.1
DISTANCE_POLL = 0.1
# The flipper's up stroke as the user gave it on 2026-12-23; the down stroke is assumed equal.
STROKE = 0.9
# From the vacuum valve opening to the switch, on the flipper (application knowledge base, RCM-73).
VACUUM_BUILD = 0.04
# Assumed: how long vacuum must hold steady when that replaces the settle time.
STEADY = 0.05
# The robot node's own settle after its grip (grip_settle_s in polymx_qc.launch.py).
GRIP_SETTLE = 0.3
# From the stop byte's write to the arm's stop (driver knowledge base, MESH-90).
ARM_STOP = (0.034, 0.039)
# flexcompose.release.yaml: the speed of the descent onto the input stack and onto the sled, mm/s, and
# the slow descent's length above the measured stack top, mm.
INPUT_SEAL_SPEED = 10
SLED_SEAL_SPEED = 100
SLOW_ABOVE_TOP = 10

rng = random.Random(1)
phase = lambda period: rng.uniform(0, period)
send = lambda: rng.choice(DELAYS["dispatch_to_handler_s"])
answer = lambda: rng.choice(DELAYS["handler_to_next_dispatch_s"])


def flipper_take(way, blow_off_ends_at_up=False):
    """Sled arrived -> the robot is commanded to the raised flipper."""
    def hop():
        return 0 if way == "server" else send() + answer()

    def stroke(at):
        on_wire = lambda t: (math.floor(t / CYCLE) + 1) * CYCLE
        seen = on_wire(on_wire(at + (0 if way == "server" else RPC)) + STROKE)
        if way == "server":
            return seen
        if way == "events":
            return seen + 2 * RPC + hop()
        read = at
        while read < seen:
            read += S.flipper_wait_step_s + RPC
        status = seen + phase(S.flipper_status_period_s) + 4 * RPC + send()
        return max(read + 2 * RPC + answer(), status) + send()

    at = phase(CYCLE) + {"today": phase(S.sled_return_poll_s) + 3 * RPC, "events": RPC, "server": 0}[way]
    at = stroke(at + hop()) + S.flip_vacuum_debounce_blank_s + S.flip_vacuum_seal_poll_s + S.flip_vacuum_settle_s
    opened = at + hop() + (0 if way == "server" else 4 * RPC)
    up = stroke(opened + hop())
    return (up if blow_off_ends_at_up else max(up, opened + S.sled_release_min_s)) + send() + answer()


def robot_let_go(way):
    """Vacuum gone after the robot's release -> confirmed at the stage's end, and again at the next one's start."""
    if way != "today":
        return RELEASE_POLL
    iteration = RELEASE_POLL + 5 * RPC
    return phase(iteration) + iteration + 5 * RPC + iteration + 5 * RPC


def robot_seal(way):
    """Switch on -> seal confirmed: two reads one period apart, kept as a hold time."""
    return SWITCH_PERIOD + (phase(SWITCH_PERIOD) + 2 * RPC if way == "today" else RPC)


def flipper_to_robot(way):
    settled = robot_seal(way) + (phase(SWITCH_PERIOD) if way == "today" else 0)
    return settled + (0 if way == "server" else send() + 4 * RPC + send())


def pickup_stop(way):
    return robot_seal(way) + send() + phase(DRIVER_POLL)


def sled_pickup(way):
    """The stop on the seal, then the sled's release_begin and release_end commands."""
    return pickup_stop(way) + (0 if way == "server" else 2 * (2 * send()) + 7 * RPC)


def stop_delay(way):
    """Vacuum switch changes -> the arm stands still. "wired": a server output stops the arm itself."""
    if way == "wired":
        return phase(CYCLE) + SWITCH_PERIOD + CYCLE + rng.uniform(*ARM_STOP)
    first_read = phase(CYCLE) + (phase(SWITCH_PERIOD) if way == "today" else 0)
    driver = 0 if way == "events to the driver" else phase(DRIVER_POLL)
    return first_read + SWITCH_PERIOD + RPC + send() + driver + rng.uniform(*ARM_STOP)


def mean(value):
    return statistics.mean(value() for _ in range(RUNS))


SITES = (
    ("flipper takes from sled", 1, flipper_take),
    ("robot takes from flipper", 1, flipper_to_robot),
    ("robot takes from sled", 1, sled_pickup),
    ("robot takes from input stack", 1, pickup_stop),
    ("robot has let go (sled twice, output)", 3, robot_let_go),
    ("sled at scan start", 2, lambda way: phase(OUTBOUND_POLL) + 2 * RPC if way == "today" else RPC),
    ("sled back after scan B", 1, lambda way: phase(S.sled_return_poll_s) + 3 * RPC if way == "today" else RPC),
    ("input stack height after a pick", 1, lambda way: phase(DISTANCE_POLL) + 3 * RPC if way == "today" else RPC),
    ("stack heights before each robot stage", 7, lambda way: 3 * RPC if way == "today" else 0),
    ("flipper reserved for the robot", 2, lambda way: 3 * RPC + phase(SWITCH_PERIOD) if way == "today" else 0),
)


IDEAS = (
    ("sled's blow-off ends at flipper up", 1, lambda: mean(lambda: flipper_take("server"))
     - mean(lambda: flipper_take("server", blow_off_ends_at_up=True))),
    ("flipper vacuum opens during the stroke", 1, lambda: S.flip_vacuum_debounce_blank_s),
    ("flipper grip: steady vacuum, no settle", 1, lambda: S.flip_vacuum_seal_poll_s + S.flip_vacuum_settle_s
     - VACUUM_BUILD - STEADY),
    ("robot leaves the sled during its blow-off", 1, lambda: S.sled_release_min_s),
    ("let-go read from the signal's history", 3, lambda: RELEASE_POLL),
    ("flipper releases during the robot's settle", 1, lambda: GRIP_SETTLE),
    ("sled releases during the robot's settle", 1, lambda: GRIP_SETTLE),
    ("stack height from a rolling window", 1, lambda: 2 * DISTANCE_POLL),
    ("station conditions checked every cycle", 8, lambda: mean(
        lambda: max(phase(S.flipper_status_period_s), phase(S.sled_status_period_s)))),
    ("input stack descent at twice the speed", 1, lambda: SLOW_ABOVE_TOP / INPUT_SEAL_SPEED / 2),
)


def main():
    print(f"{'saved per plate, ms':44}{'times':>6}{'events':>8}{'server':>8}{'total':>8}")
    sums = [0.0, 0.0]
    for name, times, reaction in SITES:
        today, events, server = (mean(lambda: reaction(way)) * 1000 for way in ("today", "events", "server"))
        saved = [(today - events) * times, (events - server) * times]
        print(f"{name:44}{times:>6}{saved[0]:8.0f}{saved[1]:8.0f}{sum(saved):8.0f}")
        sums = [total + part for total, part in zip(sums, saved)]
    print(f"{'sum':50}{sums[0]:8.0f}{sums[1]:8.0f}{sum(sums):8.0f}")

    print("\non top of that, with changed rules, at most")
    extra = 0.0
    for name, times, saving in IDEAS:
        saved = saving() * times * 1000
        print(f"{name:44}{times:>6}{saved:24.0f}")
        extra += saved
    print(f"{'sum':50}{extra:24.0f}\n{'both':50}{extra + sum(sums):24.0f}")

    print(f"\n{'robot overtravel after the seal':34}{'ms':>6}{'mm at the input stack':>24}{'mm at the sled':>16}")
    for way in ("today", "events", "events to the driver", "wired"):
        delay = mean(lambda: stop_delay(way))
        print(f"{way:34}{delay * 1000:6.0f}{delay * INPUT_SEAL_SPEED:24.1f}{delay * SLED_SEAL_SPEED:16.1f}")


main()
