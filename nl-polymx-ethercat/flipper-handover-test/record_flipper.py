#!/usr/bin/env python3
"""Record the flipper's strokes and vacuum whenever they happen, and never command anything.

    python3 record_flipper.py <host:50051>          record until Ctrl+C, then print the times
    python3 record_flipper.py --summary <file>...   print the times of earlier recordings

It opens no session with the server, so it cannot own or set an output. It needs the 0.0.5 ethercat_client:
PYTHONPATH=<nl-polymx-ethercat>/client.

The server streams its inputs, so a switch is timed to about a server cycle plus the network. It has no stream
for outputs: those are read every --poll-ms, and a change is dated halfway between the two reads around it.
"""
import argparse
import json
import statistics
import threading
import time
from datetime import datetime
from pathlib import Path

INPUTS = ("FlipperAtUp", "FlipperAtDown", "FlipperVacuumPresent")
OUTPUTS = ("FlipperUp", "FlipperDown", "FlipperVacuum", "SledRelease")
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
            self._show(record["wall"], record.get("signal", "gap"), record.get("value", record.get("reason")))


def follow_input(stub, messages, name, recording, stop):
    first = True
    for value in stub.Watch(messages.Selector(name=name)):
        recording.add(signal=name, value=value.state, first=first)
        first = False
        if stop.is_set():
            return
    raise ConnectionError("the server ended the stream")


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


def keep_trying(follow, recording, stop):
    """Follow until stopped. A lost connection becomes a gap in the recording, so no time spans it."""
    while not stop.is_set():
        try:
            follow()
        except Exception as error:
            if stop.is_set():
                return
            code = getattr(error, "code", None)
            recording.add(reason=code().name if callable(code) else repr(error))
            stop.wait(RETRY_S)


def record(address, path, poll_s, stop, show=print):
    import grpc
    from ethercat_client import signal_pb2, signal_pb2_grpc

    with grpc.insecure_channel(address) as channel:
        stub = signal_pb2_grpc.SignalStub(channel)
        declared = {signal.name for signal in stub.Describe(signal_pb2.Empty(), timeout=5).signals}
        if missing := {*INPUTS, *OUTPUTS} - declared:
            raise SystemExit(f"this machine has no {', '.join(sorted(missing))}")
        recording = Recording(path, show)
        jobs = [lambda name=name: follow_input(stub, signal_pb2, name, recording, stop) for name in INPUTS]
        jobs.append(lambda: poll_outputs(stub, signal_pb2, OUTPUTS, poll_s, recording, stop))
        for job in jobs:
            threading.Thread(target=keep_trying, args=(job, recording, stop), daemon=True).start()
        show(f"recording to {path}, Ctrl+C ends it")
        while not stop.wait(0.5):
            pass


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


def print_summary(paths):
    total = {name: [] for name, *_ in TIMES}
    for path in paths:
        for name, values in durations(map(json.loads, Path(path).read_text().splitlines())).items():
            total[name] += values
    print(f"\n{'ms':36}{'count':>7}{'median':>8}{'fastest':>9}{'slowest':>9}")
    for name, values in total.items():
        shown = (statistics.median(values), min(values), max(values)) if values else ()
        print(f"{name:36}{len(values):7}" + "".join(f"{value * 1000:{width}.0f}" for value, width in zip(shown, (8, 9, 9))))


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("address", nargs="?", help="the EtherCAT server, host:port")
    parser.add_argument("--summary", nargs="+", metavar="FILE")
    parser.add_argument("--poll-ms", type=float, default=20)
    parser.add_argument("--out", type=Path, default=Path(__file__).parent / "recordings")
    args = parser.parse_args()
    if bool(args.address) == bool(args.summary):
        parser.error("give an address to record, or --summary with files")
    if args.summary:
        return print_summary(args.summary)
    args.out.mkdir(parents=True, exist_ok=True)
    path = args.out / f"flipper-{datetime.now():%Y%m%dT%H%M%S}.jsonl"
    stop = threading.Event()
    try:
        record(args.address, path, args.poll_ms / 1000, stop)
    except KeyboardInterrupt:
        stop.set()
        print_summary([path])


if __name__ == "__main__":
    main()
