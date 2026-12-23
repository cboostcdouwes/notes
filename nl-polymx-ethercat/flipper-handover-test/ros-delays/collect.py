"""Turn the logs of run.sh into delays.json: python3 collect.py <logs folder> <image>."""
import json
import platform
import re
import sys
from pathlib import Path

LINE = re.compile(r"\[(\d+\.\d+)\] \[\w+\]: (.*)")
# Their wait_for is met by what the handler publishes itself, so the time from the handler's end to
# the next dispatch is ROS and the engine only. lower and lift also wait for a status poll.
NO_STATUS_POLL = ("flip_controller.vacuum_on", "slide_controller.release_begin", "slide_controller.release_end")
STEPS = ("flip_controller.lower", "flip_controller.vacuum_on", "slide_controller.release_begin",
         "flip_controller.lift", "slide_controller.release_end")


def lines(path):
    return [(float(m[1]), m[2]) for m in map(LINE.search, open(path)) if m]


def main(folder, image):
    dispatched = [(at, text.split()[2]) for at, text in lines(folder / "machine.log") if text.startswith("dispatch")]
    handled = {"flip_controller": lines(folder / "flip.log"), "slide_controller": lines(folder / "slide.log")}
    to_handler, to_next, total, from_grip, started, gripping = [], [], [], [], None, None
    for (at, command), (next_at, _) in zip(dispatched, dispatched[1:]):
        node, op = command.split(".")
        if command not in STEPS:
            continue
        begin, end = [t for t, text in handled[node] if t > at and f"op={op} " in text][:2]
        to_handler.append(begin - at)
        if command in NO_STATUS_POLL:
            to_next.append(next_at - end)
        if command == STEPS[0]:
            started = at
        if command == STEPS[1]:
            gripping = begin
        if command == STEPS[-1]:
            from_grip.append(next_at - gripping)
            total.append(next_at - started)
    print(json.dumps(dict(
        image=image, host=platform.node(),
        dispatch_to_handler_s=[round(v, 6) for v in to_handler],
        handler_to_next_dispatch_s=[round(v, 6) for v in to_next],
        lower_dispatch_to_after_release_end_s=[round(v, 6) for v in total],
        grip_handler_to_after_release_end_s=[round(v, 6) for v in from_grip]), indent=1))


main(Path(sys.argv[1]), sys.argv[2])
