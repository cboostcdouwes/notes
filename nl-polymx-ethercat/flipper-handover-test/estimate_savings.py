#!/usr/bin/env python3
"""Estimate what events and in-server steps save at each EtherCAT reaction of a plate's cycle.

A calculation, not a measurement: python3 estimate_savings.py
Sites and their code: ../flipper-handover-performance-test.md, second appendix. Fixed waits are kept.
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

rng = random.Random(1)
phase = lambda period: rng.uniform(0, period)
send = lambda: rng.choice(DELAYS["dispatch_to_handler_s"])
answer = lambda: rng.choice(DELAYS["handler_to_next_dispatch_s"])


def flipper_take(way, stroke_s):
    """Sled arrived -> the robot is commanded to the raised flipper."""
    def hop():
        return 0 if way == "server" else send() + answer()

    def stroke(at):
        on_wire = lambda t: (math.floor(t / CYCLE) + 1) * CYCLE
        seen = on_wire(on_wire(at + (0 if way == "server" else RPC)) + stroke_s)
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
    return max(stroke(opened + hop()), opened + S.sled_release_min_s) + send() + answer()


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


SITES = (
    ("flipper takes from sled, 0.3 s stroke", 1, lambda way: flipper_take(way, 0.3)),
    ("flipper takes from sled, 1.2 s stroke", 0, lambda way: flipper_take(way, 1.2)),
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


def main():
    print(f"{'saved per plate, ms':42}{'times':>6}{'events':>8}{'server':>8}{'total':>8}")
    sums = [0.0, 0.0]
    for name, times, reaction in SITES:
        today, events, server = (statistics.mean(reaction(way) for _ in range(RUNS)) * 1000
                                 for way in ("today", "events", "server"))
        saved = [(today - events) * (times or 1), (events - server) * (times or 1)]
        print(f"{name:42}{times or '(1)':>6}{saved[0]:8.0f}{saved[1]:8.0f}{sum(saved):8.0f}")
        if times:
            sums = [total + part for total, part in zip(sums, saved)]
    print(f"{'sum, with the short stroke':48}{sums[0]:8.0f}{sums[1]:8.0f}{sum(sums):8.0f}")


main()
