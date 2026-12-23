#!/usr/bin/env python3
"""Record what the machine's stations do in a cycle whenever they do it, and never command anything.

    python3 record_cycle.py <host:50051>          record until Ctrl+C, then print the times
    python3 record_cycle.py --summary <file>...   print the times of earlier recordings
    python3 record_cycle.py --changes <file>      print every change of a recording in order

It opens no session with the server, so it cannot own or set an output. It needs the 0.0.5 ethercat_client:
PYTHONPATH=<nl-polymx-ethercat>/client.

Recorded: every input outside the safety program, the valves of the flipper, the robot gripper and the sled,
the sled's starts and stops with its position, and the stack distances when they change by --distance-step-mm.

The server streams inputs, sled and distances, so those are timed to about a server cycle plus the network. It
has no stream for outputs: those are read every --poll-ms, and a change is dated halfway between the two reads
around it.
"""
import argparse
import json
import statistics
import threading
import time
from datetime import datetime
from pathlib import Path

SAFETY_GROUP = "Safety"
SAFETY_CHAIN = "SafetyActive"
VALVE_GROUPS = ("Flipper", "Robot gripper", "Sled vacuum")
SLED = "SledMoving"
DISTANCE = "Distance"
DISTANCE_SENSORS = 3
RETRY_S = 1.0
RPC_TIMEOUT_S = 1.0
# Longer than any real step: the application gives a stroke 5 s (flip_stroke_timeout_s in settings.json).
LONGEST_S = 10.0

ON, OFF = True, False
# What is timed: its name, the change that starts it, the change that ends it, the changes that void it.
TIMES = (
    ("down: command to end switch", ("FlipperDown", ON), ("FlipperAtDown", ON), (("FlipperUp", ON),)),
    ("down: switch to switch", ("FlipperAtUp", OFF), ("FlipperAtDown", ON), (("FlipperAtUp", ON),)),
    ("up: command to end switch", ("FlipperUp", ON), ("FlipperAtUp", ON), (("FlipperDown", ON),)),
    ("up: switch to switch", ("FlipperAtDown", OFF), ("FlipperAtUp", ON), (("FlipperAtDown", ON),)),
    ("vacuum: valve to switch", ("FlipperVacuum", ON), ("FlipperVacuumPresent", ON), (("FlipperVacuum", OFF),)),
    ("down until up is commanded", ("FlipperAtDown", ON), ("FlipperUp", ON), (("FlipperAtDown", OFF),)),
    ("sled blow-off: open to close", ("SledRelease", ON), ("SledRelease", OFF), ()),
    ("sled blow-off open to flipper up", ("SledRelease", ON), ("FlipperAtUp", ON), (("FlipperDown", ON),)),
    ("sled move", (SLED, ON), (SLED, OFF), ()),
    ("sled stopped until flipper down", (SLED, OFF), ("FlipperDown", ON), ((SLED, ON),)),
    ("sled vacuum: valve to switch", ("SledVacuum", ON), ("SledVacuumPresent", ON), (("SledVacuum", OFF),)),
    ("robot vacuum: valve to switch", ("RobotVacuum", ON), ("RobotVacuumPresent", ON), (("RobotVacuum", OFF),)),
    ("robot vacuum: valve to pressed", ("RobotVacuum", ON), ("RobotGripperPressed", ON), (("RobotVacuum", OFF),)),
    ("robot pressed to vacuum", ("RobotGripperPressed", ON), ("RobotVacuumPresent", ON),
     (("RobotGripperPressed", OFF),)),
    ("robot pressed: on to off", ("RobotGripperPressed", ON), ("RobotGripperPressed", OFF), ()),
    ("flipper up until robot has vacuum", ("FlipperAtUp", ON), ("RobotVacuumPresent", ON), (("FlipperDown", ON),)),
    ("robot vacuum to flipper valve off", ("RobotVacuumPresent", ON), ("FlipperVacuum", OFF),
     (("RobotVacuumPresent", OFF),)),
    ("robot vacuum to sled blow-off", ("RobotVacuumPresent", ON), ("SledRelease", ON),
     (("RobotVacuumPresent", OFF), ("FlipperDown", ON))),
    ("robot blow-off to vacuum gone", ("RobotRelease", ON), ("RobotVacuumPresent", OFF), (("RobotVacuum", ON),)),
    ("robot blow-off: open to close", ("RobotRelease", ON), ("RobotRelease", OFF), ()),
)


class Recording:
    """The changes of one run, written to a file as they come."""

    def __init__(self, path, show=print):
        self._file = open(path, "x")
        self._lock = threading.Lock()
        self._show = show

    def add(self, **record):
        record = {"at": time.monotonic(), "wall": datetime.now().isoformat(timespec="milliseconds"), **record}
        with self._lock:
            self._file.write(json.dumps(record) + "\n")
            self._file.flush()
        if "signal" not in record or not record["first"]:
            self._show(record["wall"], record.get("signal", "gap"), record.get("value", record.get("reason")),
                       *(f"{record[key]} mm" for key in ("position_mm",) if key in record))


def follow(stream, changes, recording, stop):
    """Record what changes(message) makes of each message: None, or a signal, its value and more fields."""
    last = None
    for message in stream:
        if stop.is_set():
            return
        if (change := changes(message, last)) is not None:
            recording.add(first=last is None, **change)
            last = change
    raise ConnectionError("the server ended the stream")


def input_change(name):
    return lambda message, last: {"signal": name, "value": message.state}


def sled_change(message, last):
    moving = message.speed_mm_s != 0
    if last is None or moving != last["value"]:
        return {"signal": SLED, "value": moving, "position_mm": message.position_mm}
    return None


def distance_change(sensor, step_mm):
    def change(message, last):
        value = message.measurement if message.valid else None
        if last is not None:
            before = last["value"]
            if value == before or None not in (value, before) and abs(value - before) < step_mm:
                return None
        return {"signal": f"{DISTANCE}{sensor}", "value": value}
    return change


def poll_outputs(stub, messages, names, period_s, recording, stop):
    last = {}
    while not stop.is_set():
        began = time.monotonic()
        for name in names:
            asked = time.monotonic()
            state = stub.Get(messages.Selector(name=name), timeout=RPC_TIMEOUT_S).state
            read_at = (asked + time.monotonic()) / 2
            previous_at, previous = last.get(name, (read_at, None))
            if state != previous:
                recording.add(signal=name, value=state, first=previous is None, at=(previous_at + read_at) / 2)
            last[name] = (read_at, state)
        stop.wait(max(0.0, began + period_s - time.monotonic()))


def keep_trying(job, recording, stop):
    """Follow until stopped. A lost connection becomes a gap in the recording, so no time spans it."""
    while not stop.is_set():
        try:
            job()
        except Exception as error:
            if stop.is_set():
                return
            code = getattr(error, "code", None)
            recording.add(reason=code().name if callable(code) else repr(error))
            stop.wait(RETRY_S)


def record(address, path, poll_s, distance_step_mm, stop, show=print):
    import grpc
    from ethercat_client import distancesensor_pb2, distancesensor_pb2_grpc, signal_pb2, signal_pb2_grpc
    from ethercat_client import sled_pb2, sled_pb2_grpc

    with grpc.insecure_channel(address) as channel:
        signals = signal_pb2_grpc.SignalStub(channel)
        sled = sled_pb2_grpc.SledStub(channel)
        distance = distancesensor_pb2_grpc.DistanceSensorStub(channel)
        declared = signals.Describe(signal_pb2.Empty(), timeout=5).signals
        inputs = [signal.name for signal in declared if signal.direction == signal_pb2.Input
                  and (signal.group != SAFETY_GROUP or signal.name == SAFETY_CHAIN)]
        valves = [signal.name for signal in declared if signal.direction == signal_pb2.Output
                  and signal.kind == signal_pb2.Digital and signal.group in VALVE_GROUPS]
        recording = Recording(path, show)
        jobs = [lambda name=name: follow(signals.Watch(signal_pb2.Selector(name=name)), input_change(name),
                                         recording, stop) for name in inputs]
        jobs.append(lambda: follow(sled.GetStateChange(sled_pb2.Empty()), sled_change, recording, stop))
        jobs += [lambda sensor=sensor: follow(
            distance.GetDistanceChange(distancesensor_pb2.GetDistanceRequest(sensor=sensor)),
            distance_change(sensor, distance_step_mm), recording, stop) for sensor in range(DISTANCE_SENSORS)]
        jobs.append(lambda: poll_outputs(signals, signal_pb2, valves, poll_s, recording, stop))
        for job in jobs:
            threading.Thread(target=keep_trying, args=(job, recording, stop), daemon=True).start()
        show(f"recording {', '.join([*inputs, *valves])}, the sled and {DISTANCE_SENSORS} distances to {path}, "
             "Ctrl+C ends it")
        try:
            while not stop.wait(0.5):
                pass
        finally:
            stop.set()  # before the channel closes, so its end is not recorded as a gap


def durations(records):
    """{name: [seconds]} of one recording."""
    found = {name: [] for name, *_ in TIMES}
    begun = {}
    for entry in sorted(records, key=lambda entry: entry["at"]):
        if "signal" not in entry or entry["first"]:
            if "signal" not in entry:
                begun.clear()
            continue
        change = (entry["signal"], entry["value"])
        for name, start, end, voids in TIMES:
            if change == end and name in begun:
                elapsed = entry["at"] - begun.pop(name)
                if elapsed <= LONGEST_S:
                    found[name].append(elapsed)
            elif change in voids:
                begun.pop(name, None)
            if change == start:
                begun[name] = entry["at"]
    return found


def read(path):
    return [json.loads(line) for line in Path(path).read_text().splitlines()]


def print_changes(path):
    began = None
    for entry in sorted(read(path), key=lambda entry: entry["at"]):
        if entry.get("first"):
            continue
        began = entry["at"] if began is None else began
        position = f"at {entry['position_mm']} mm" if "position_mm" in entry else ""
        print(f"{entry['wall']}{entry['at'] - began:11.3f}  {entry.get('signal', 'gap'):22}",
              entry.get("value", entry.get("reason")), position)


def print_summary(paths):
    total = {name: [] for name, *_ in TIMES}
    for path in paths:
        for name, values in durations(read(path)).items():
            total[name] += values
    print(f"\n{'ms':36}{'count':>7}{'median':>8}{'fastest':>9}{'slowest':>9}")
    for name, values in total.items():
        shown = (statistics.median(values), min(values), max(values)) if values else ()
        print(f"{name:36}{len(values):7}" + "".join(f"{value * 1000:{width}.0f}" for value, width in zip(shown, (8, 9, 9))))


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("address", nargs="?", help="the EtherCAT server, host:port")
    parser.add_argument("--summary", nargs="+", metavar="FILE")
    parser.add_argument("--changes", metavar="FILE")
    parser.add_argument("--distance-step-mm", type=int, default=3)
    parser.add_argument("--poll-ms", type=float, default=20)
    parser.add_argument("--out", type=Path, default=Path(__file__).parent / "recordings")
    args = parser.parse_args()
    if sum(map(bool, (args.address, args.summary, args.changes))) != 1:
        parser.error("give an address to record, --summary with files, or --changes with a file")
    if args.changes:
        return print_changes(args.changes)
    if args.summary:
        return print_summary(args.summary)
    args.out.mkdir(parents=True, exist_ok=True)
    path = args.out / f"cycle-{datetime.now():%Y%m%dT%H%M%S}.jsonl"
    stop = threading.Event()
    try:
        record(args.address, path, args.poll_ms / 1000, args.distance_step_mm, stop)
    except KeyboardInterrupt:
        print_summary([path])


if __name__ == "__main__":
    main()
