#!/usr/bin/env python3
"""Repeat the hand-over of a plate from the sled to the flipper with the QC application's own steps and waits.

The sequence and its sources: ../flipper-handover-performance-test.md, appendix.
The application's values: settings.json (extract_settings.py). Its ROS delays: ros-delays/delays.json.

Run it on the machine's own PC, as the application does, from this folder:

    python3 handover.py --check          reads only: may a run start?
    python3 handover.py --run            100 hand-overs, after a typed confirmation

It needs the 0.0.5 ethercat_client: PYTHONPATH=<nl-polymx-ethercat>/client, or the release image:

    docker run --rm -it --network host -v "$PWD:/test" --entrypoint python3 <release image> /test/handover.py --check

Before --run: the QC application stopped, the robot clear of the flipper and the sled, one plate on the sled
at its load position, the flipper raised and empty. The sled and the flipper move; stay at an E-stop.
"""
import argparse
import json
import random
import statistics
import sys
import threading
import time
from pathlib import Path
from types import SimpleNamespace

from ethercat_client import EthercatClient, Sensor, SledState

HERE = Path(__file__).parent
WATCHED = ("FlipperAtDown", "FlipperAtUp", "FlipperVacuumPresent", "SledVacuumPresent")


class HandoverStopped(RuntimeError):
    pass


class RosDelay:
    """The application's time between its engine and a station node, drawn from the measured samples."""

    def __init__(self, samples=None, seed=None):
        self._samples = samples
        self._random = random.Random(seed)

    def to_handler(self):
        return self._random.choice(self._samples["dispatch_to_handler_s"]) if self._samples else 0.0

    def to_next_dispatch(self):
        return self._random.choice(self._samples["handler_to_next_dispatch_s"]) if self._samples else 0.0


class StationStatus:
    """What a station node's free-running status timer reads and publishes, and when the engine has it."""

    def __init__(self, read, period_s, delay):
        self._read, self._period_s, self._delay = read, period_s, delay
        self._received = []
        self._changed = threading.Condition()
        self._end = threading.Event()
        self._thread = threading.Thread(target=self._poll, daemon=True)
        self._thread.start()

    def _poll(self):
        due = time.monotonic()
        while not self._end.wait(max(0.0, due - time.monotonic())):
            status = self._read()
            with self._changed:
                self._received = self._received[-9:] + [(time.monotonic() + self._delay.to_handler(), status)]
                self._changed.notify_all()
            due += self._period_s
            while due <= time.monotonic():
                due += self._period_s

    def received_when(self, condition, since, deadline, check):
        """The time the engine receives the first status from `since` on that meets `condition`."""
        while True:
            check()
            with self._changed:
                known = [(at, status) for at, status in self._received if at <= since][-1:]
                known += [(at, status) for at, status in self._received if at > since]
                for at, status in known:
                    if condition(status):
                        return at
                self._changed.wait(0.02)
            if time.monotonic() > deadline:
                raise HandoverStopped("the station status did not confirm the step in time")

    def close(self):
        self._end.set()
        self._thread.join(2.0)


class SignalTimes:
    """When this PC saw each input and the sled's state change, on a connection of its own."""

    def __init__(self, client, at_load):
        self.failure = None
        self._changes = []
        self._lock = threading.Lock()
        self._closing = False
        for name in WATCHED:
            self._follow(name, lambda name=name: client.watch_signal(name))
        self._follow("SledAtLoad", lambda: map(at_load, client.get_sled_state_stream()))

    def _follow(self, name, stream):
        def run():
            previous = None
            try:
                for value in stream():
                    if value != previous:
                        with self._lock:
                            self._changes.append((time.monotonic(), name, value))
                    previous = value
            except Exception as problem:
                if not self._closing:
                    self.failure = f"{name}: {problem}"
        threading.Thread(target=run, daemon=True).start()

    def first(self, name, value, since):
        deadline = time.monotonic() + 0.5
        while time.monotonic() < deadline:
            with self._lock:
                for at, changed, to in self._changes:
                    if changed == name and to == value and at >= since:
                        return at
            time.sleep(0.005)
        return None

    def forget(self):
        with self._lock:
            self._changes.clear()

    def closing(self):
        self._closing = True


class Rig:
    """The flipper's and the sled's node, each with its own connection, and the reads around them."""

    def __init__(self, flipper, sled, monitor, settings, delay):
        self.flipper, self.sled, self.monitor = flipper, sled, monitor
        self.settings, self.delay = settings, delay
        self.times = None
        self.stopped = False
        self._statuses = []
        self.losses = {}
        for client in (flipper, sled):
            client.on_supervision_lost = lambda snapshot, client=client: self.losses.update({id(client): snapshot.reason})

    def start(self):
        s = self.settings
        self.times = SignalTimes(self.monitor, self.at_load)
        self.flipper_status = StationStatus(self._read_flipper, s.flipper_status_period_s, self.delay)
        self.sled_status = StationStatus(self._read_sled, s.sled_status_period_s, self.delay)
        self._statuses = [self.flipper_status, self.sled_status]

    def close(self):
        if self.times:
            self.times.closing()
        for status in self._statuses:
            status.close()

    def _read_flipper(self):
        limit = self.settings.read_timeout_floor_s
        try:
            self.flipper.get_signal("FlipperVacuum", timeout=limit)
            at_up = self.flipper.get_input(Sensor.FLIPPER_AT_UP, timeout=limit)
            at_down = self.flipper.get_input(Sensor.FLIPPER_AT_DOWN, timeout=limit)
            self.flipper.get_signal("FlipperVacuumPresent", timeout=limit)
        except Exception:
            # As the node publishes it: unread switches confirm neither end, so the step's wait runs out.
            return SimpleNamespace(at_up=False, at_down=False)
        return SimpleNamespace(at_up=at_up, at_down=at_down)

    def _read_sled(self):
        try:
            state = self.sled.get_sled_state()
            self.sled.get_signal("SledVacuum")
        except Exception:
            return SimpleNamespace(at_load=False)
        return SimpleNamespace(at_load=self.at_load(state))

    def at_load(self, state):
        s = self.settings
        return (state.state == SledState.IDLE
                and abs(state.position_mm - s.slide_load_position_mm) <= s.slide_load_tolerance_mm)

    def check(self):
        if self.losses:
            raise HandoverStopped(f"supervision lost: {', '.join(self.losses.values())}")
        if self.times and self.times.failure:
            raise HandoverStopped(f"signal stream ended: {self.times.failure}")

    def pause(self, seconds):
        time.sleep(max(0.0, seconds))
        self.check()

    def pause_until(self, moment):
        self.pause(moment - time.monotonic())

    # The station nodes' operations.

    def stroke(self, up):
        s = self.settings
        coil, switch = ("FlipperUp", Sensor.FLIPPER_AT_UP) if up else ("FlipperDown", Sensor.FLIPPER_AT_DOWN)
        self.flipper.set_signal(coil, True, timeout=s.flip_rpc_timeout_s)
        commanded = time.monotonic()
        deadline = commanded + s.flip_stroke_timeout_s
        try:
            while not self.flipper.get_input(
                    switch, timeout=max(deadline - time.monotonic(), s.read_timeout_floor_s)):
                remaining = deadline - time.monotonic()
                if remaining <= 0:
                    raise HandoverStopped(f"{coil}: the end switch did not confirm; the flipper's position is unknown")
                self.pause(min(s.flipper_wait_step_s, remaining))
        finally:
            self.flipper.set_signal(coil, False, timeout=s.flip_rpc_timeout_s)
        return commanded

    def grip(self):
        s = self.settings
        self.write(self.flipper, "FlipperVacuum", True)
        opened = time.monotonic()
        deadline = opened + s.flip_vacuum_seal_timeout_s
        present_reads = 0
        while True:
            present = self.flipper.get_signal(
                "FlipperVacuumPresent", timeout=max(deadline - time.monotonic(), s.read_timeout_floor_s))
            if time.monotonic() - opened >= s.flip_vacuum_debounce_blank_s:
                present_reads = present_reads + 1 if present else 0
            if present_reads >= s.flip_vacuum_debounce_reads:
                break
            if time.monotonic() >= deadline:
                raise HandoverStopped("the flipper's vacuum was not confirmed; the sled still holds the plate")
            self.pause(s.flip_vacuum_seal_poll_s)
        self.pause_in_steps(s.flip_vacuum_settle_s, s.flipper_wait_step_s)
        return opened

    def release_begin(self):
        self.write(self.sled, "SledVacuum", False)
        vacuum_off = time.monotonic()
        self.write(self.sled, "SledRelease", True)
        opened = time.monotonic()
        self.pause_in_steps(self.settings.sled_release_lead_s, self.settings.sled_release_wait_step_s)
        self.sled.get_signal("SledVacuumPresent")
        return vacuum_off, opened

    def release_end(self, opened):
        s = self.settings
        try:
            self.pause_in_steps(opened + s.sled_release_min_s - time.monotonic(), s.sled_release_wait_step_s)
        finally:
            self.write(self.sled, "SledRelease", False)
        return time.monotonic()

    def write(self, client, name, value):
        client.set_signal(name, value)
        if client.get_signal(name) != value:
            raise HandoverStopped(f"{name} does not read back {value}")

    def pause_in_steps(self, seconds, step):
        deadline = time.monotonic() + seconds
        while (remaining := deadline - time.monotonic()) > 0:
            self.pause(min(step, remaining))

    # The sled's two moves of a scan.

    def sled_outbound(self):
        s = self.settings
        self.sled.move(s.slide_scan_start_mm, s.slide_fast_speed_mm_s, s.slide_profile_accel_mm_s2)
        self._await_sled(s.slide_scan_start_mm, 0.1)

    def sled_return(self):
        s = self.settings
        self.sled.move_profile(
            s.slide_load_position_mm, s.slide_fast_speed_mm_s, s.slide_profile_accel_mm_s2,
            transitions=((s.slide_slow_start_mm, s.slide_slow_speed_mm_s),
                         (s.slide_slow_end_mm, s.slide_fast_speed_mm_s)))
        self._await_sled(s.slide_load_position_mm, s.sled_return_poll_s)
        # The node reads the state twice more: to confirm the end position and to publish the stage "done".
        for _ in range(2):
            if not self.at_load(self.sled.get_sled_state()):
                raise HandoverStopped("the sled left its load position")

    def _await_sled(self, target, step):
        deadline = time.monotonic() + 15.0
        while True:
            self.pause(step)
            state = self.sled.get_sled_state()
            if state.safe_torque_off:
                raise HandoverStopped("the safety circuit is open")
            if state.state == SledState.IDLE:
                if abs(state.position_mm - target) > self.settings.slide_load_tolerance_mm:
                    raise HandoverStopped(f"the sled stopped at {state.position_mm} mm, not at {target} mm")
                return
            if state.state != SledState.MOVING or time.monotonic() > deadline:
                raise HandoverStopped(f"the sled is {state.state.name} at {state.position_mm} mm")


def hand_over(rig, sled_moves, laser_finish_s):
    """One hand-over in the recipe's steps; returns the times this PC saw. The flipper ends up with the plate."""
    s, delay, moment = rig.settings, rig.delay, {}
    rig.times.forget()

    def dispatched():
        rig.pause(delay.to_handler())

    def answered(ended, status=None, condition=None):
        """Wait until the engine may dispatch the next step."""
        proceed = ended + delay.to_next_dispatch()
        if status:
            proceed = max(proceed, status.received_when(condition, ended, ended + s.flip_stroke_timeout_s, rig.check))
        rig.pause_until(proceed)

    if sled_moves:
        rig.sled_outbound()
        returning = time.monotonic()
        rig.sled_return()
        answered(time.monotonic())
        moment["sled_arrived"] = rig.times.first("SledAtLoad", True, returning)
        rig.pause(laser_finish_s)
    else:
        moment["sled_arrived"] = time.monotonic()

    dispatched()
    moment["down_commanded"] = rig.stroke(up=False)
    answered(time.monotonic(), rig.flipper_status, lambda status: status.at_down and not status.at_up)

    dispatched()
    moment["vacuum_commanded"] = rig.grip()
    answered(time.monotonic())

    dispatched()
    moment["sled_vacuum_off"], moment["release_opened"] = rig.release_begin()
    answered(time.monotonic())

    dispatched()
    moment["up_commanded"] = rig.stroke(up=True)
    answered(time.monotonic(), rig.flipper_status, lambda status: status.at_up and not status.at_down)

    dispatched()
    moment["release_closed"] = rig.release_end(moment["release_opened"])
    answered(time.monotonic())
    dispatched()
    moment["robot_commanded"] = time.monotonic()

    for name, signal, since in (("at_down", "FlipperAtDown", "down_commanded"),
                                ("vacuum_present", "FlipperVacuumPresent", "vacuum_commanded"),
                                ("at_up", "FlipperAtUp", "up_commanded")):
        # A change can reach this PC just before the reply to the command that caused it.
        moment[name] = rig.times.first(signal, True, moment[since] - 0.02)
    unseen = [name for name, at in moment.items() if at is None]
    if unseen:
        raise HandoverStopped(f"not seen on the signal streams: {', '.join(unseen)}")
    return moment


def put_back(rig):
    """Return the plate to the sled, for the next hand-over. Not a sequence of the application, not timed."""
    s = rig.settings
    rig.stroke(up=False)
    if rig.sled.get_signal("SledRelease"):
        raise HandoverStopped("the sled's blow-off is still open")
    rig.write(rig.sled, "SledVacuum", True)
    # Opening the flipper's release drops its vacuum: the server's interlock.
    rig.write(rig.flipper, "FlipperRelease", True)
    try:
        rig.pause_in_steps(s.flip_valve_dwell_s, s.flipper_wait_step_s)
        if rig.flipper.get_signal("FlipperVacuumPresent"):
            raise HandoverStopped("the flipper still holds the plate; it stays down")
        rig.stroke(up=True)
    finally:
        rig.write(rig.flipper, "FlipperRelease", False)
    require_clear_for_sled(rig)


def require_clear_for_sled(rig):
    held = rig.flipper.get_signal("FlipperVacuum") or rig.flipper.get_signal("FlipperVacuumPresent")
    if held or not rig.flipper.get_input(Sensor.FLIPPER_AT_UP) or rig.flipper.get_input(Sensor.FLIPPER_AT_DOWN):
        raise HandoverStopped("the flipper is not raised and empty")


def refusals(rig, own_sessions):
    """Why a run may not start now; reads only."""
    monitor, reasons = rig.monitor, []
    sessions = monitor.bus_stub.GetSessions(empty_request(), timeout=2.0).sessions
    others = [session for session in sessions if session.id not in own_sessions]
    if any(session.owns for session in others):
        reasons.append("another client drives outputs: stop the QC application and the web panel's controls")
    if not monitor.get_signal("SafetyActive"):
        reasons.append("the safety outputs are off")
    state = monitor.get_sled_state()
    if state.safe_torque_off:
        reasons.append("the sled's safe torque off is open")
    if not rig.at_load(state):
        reasons.append(f"the sled is {state.state.name} at {state.position_mm} mm, not idle at its load position")
    if not monitor.get_signal("FlipperAtUp") or monitor.get_signal("FlipperAtDown"):
        reasons.append("the flipper is not up")
    for name in ("FlipperVacuum", "FlipperVacuumPresent", "FlipperRelease", "SledRelease", "FlipperUp", "FlipperDown"):
        if monitor.get_signal(name):
            reasons.append(f"{name} is on")
    return reasons, len(others)


def empty_request():
    from ethercat_client import bus_pb2
    return bus_pb2.Empty()


def make_safe(rig):
    """After a failure: no coil or blow-off stays on, the sled stops, and both vacuums stay as they are.

    A connection that lost its outputs writes nothing more: the server gave them their fallback, or
    another client has them, and a write would take them back.
    """
    problems = []
    for client, name in ((rig.flipper, "FlipperUp"), (rig.flipper, "FlipperDown"),
                         (rig.flipper, "FlipperRelease"), (rig.sled, "SledRelease")):
        if id(client) in rig.losses:
            problems.append(f"{name} not written, its connection lost its outputs: check it")
            continue
        try:
            client.set_signal(name, False)
        except Exception as problem:
            problems.append(f"{name} may still be on: {problem}")
    try:
        if rig.sled.get_sled_state().state == SledState.MOVING:
            if id(rig.sled) in rig.losses:
                problems.append("the sled moves and is not stopped from here: its connection lost its outputs")
            else:
                rig.sled.stop()
    except Exception as problem:
        problems.append(f"the sled may still move: {problem}")
    return problems


INTERVALS = (
    ("sled arrived -> down commanded", "sled_arrived", "down_commanded"),
    ("  down stroke", "down_commanded", "at_down"),
    ("at down -> flipper vacuum on", "at_down", "vacuum_commanded"),
    ("  vacuum builds", "vacuum_commanded", "vacuum_present"),
    ("vacuum present -> sled vacuum off", "vacuum_present", "sled_vacuum_off"),
    ("sled release open -> up commanded", "release_opened", "up_commanded"),
    ("  up stroke", "up_commanded", "at_up"),
    ("at up -> robot commanded", "at_up", "robot_commanded"),
    ("WHOLE: sled arrived -> at up", "sled_arrived", "at_up"),
    ("WHOLE: sled arrived -> robot commanded", "sled_arrived", "robot_commanded"),
)


def summary(moments):
    rows = [f"{len(moments)} hand-overs, ms{'':25}median  slowest"]
    for title, begin, end in INTERVALS:
        took = [1000 * (moment[end] - moment[begin]) for moment in moments]
        rows.append(f"{title:42}{statistics.median(took):8.1f} {max(took):8.1f}")
    return "\n".join(rows)


def run(rig, count, results, *, sled_moves=True, laser_finish_s=0.0, settle_s=0.5, progress=print):
    """Do `count` hand-overs, writing each to `results`; returns their times. Leaves the plate on the sled."""
    moments = []
    try:
        rig.write(rig.sled, "SledVacuum", True)
        rig.start()
        rig.pause(settle_s)
        for number in range(1, count + 1):
            require_clear_for_sled(rig)
            moment = hand_over(rig, sled_moves, laser_finish_s)
            moments.append(moment)
            start = moment["sled_arrived"]
            results.write(json.dumps({name: round(at - start, 6) for name, at in moment.items()}) + "\n")
            results.flush()
            progress(f"{number}/{count}: {1000 * (moment['at_up'] - start):.0f} ms to at up")
            put_back(rig)
            rig.pause(settle_s)
    except BaseException as problem:
        for line in make_safe(rig):
            progress(line)
        progress(f"stopped: {problem or type(problem).__name__}. Both vacuums are as they were: a plate may hang "
                 "on the flipper.")
        rig.stopped = True
        if not isinstance(problem, (HandoverStopped, KeyboardInterrupt)):
            raise
    finally:
        rig.close()
    return moments


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--check", action="store_true", help="read whether a run may start; command nothing")
    mode.add_argument("--run", action="store_true", help="move the machine")
    parser.add_argument("--address", default="127.0.0.1:50051")
    parser.add_argument("--count", type=int, default=100)
    parser.add_argument("--start", choices=("sled-arrival", "parked"), default="sled-arrival",
                        help="sled-arrival: a scan's two sled moves before every hand-over; parked: the sled stays")
    parser.add_argument("--ros-delay", choices=("measured", "none"), default="measured",
                        help="none: a bare client without the application's engine and nodes")
    parser.add_argument("--laser-finish-s", type=float, default=0.0,
                        help="the application's wait for the laser result and the robot between arrival and down")
    parser.add_argument("--label", default="A", help="names the results file")
    args = parser.parse_args()

    settings = SimpleNamespace(**json.loads((HERE / "settings.json").read_text()))
    samples = json.loads((HERE / "ros-delays/delays.json").read_text()) if args.ros_delay == "measured" else None
    clients = []
    try:
        for limit in (settings.flip_rpc_timeout_s, settings.slide_rpc_timeout_s, None):
            clients.append(EthercatClient(args.address, timeout=limit))
        rig = Rig(*clients, settings, RosDelay(samples))
        own_sessions = [client.session_id for client in clients]
        reasons, others = refusals(rig, own_sessions)
        print("\n".join(f"not ready: {reason}" for reason in reasons) or "ready")
        print(f"{others} other client(s) connected")
        if reasons or args.check:
            return 1 if reasons else 0

        moves = "The sled travels its full scan and the flipper" if args.start == "sled-arrival" else "The flipper"
        print(f"{moves} moves {args.count} times. The robot must be clear and stay still, the QC application "
              "stopped, one plate on the sled.")
        if input("Type 'robot clear' to start: ").strip() != "robot clear":
            return 1
        reasons, _ = refusals(rig, own_sessions)
        if reasons:
            print("\n".join(f"not ready: {reason}" for reason in reasons))
            return 1
        folder = HERE / "results"
        folder.mkdir(exist_ok=True)
        path = folder / f"{time.strftime('%Y%m%d-%H%M%S')}-{args.label}.jsonl"
        with open(path, "w") as results:
            results.write(json.dumps(dict(vars(args), settings=vars(settings),
                                          server=clients[0].hello_result.server_version)) + "\n")
            moments = run(rig, args.count, results, sled_moves=args.start == "sled-arrival",
                          laser_finish_s=args.laser_finish_s)
        if moments:
            print(summary(moments))
        print(path)
        return 1 if rig.stopped else 0
    finally:
        for client in clients:
            client.close()


if __name__ == "__main__":
    sys.exit(main())
