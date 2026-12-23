"""Run from this folder with nl-polymx-ethercat's client: <client>/.venv/bin/python -m pytest, PYTHONPATH=<client>."""
import io
import json
import statistics
import threading
import time
from types import SimpleNamespace

import pytest
from ethercat_client import SledState
from ethercat_client.testing import FakeEthercatClient

import handover

SETTINGS = json.loads((handover.HERE / "settings.json").read_text())
DELAYS = json.loads((handover.HERE / "ros-delays/delays.json").read_text())
STROKE_S = 0.1


class FakeMachine(FakeEthercatClient):
    """Both stations behind one client: strokes take STROKE_S as in the measured simulation, a sled move 0.2 s."""

    def __init__(self, **values):
        super().__init__()
        self.values.update({"SafetyActive": True, "FlipperAtUp": True, **values})
        self.position, self.arrival, self.sled_moves, self.stopped = SETTINGS["slide_load_position_mm"], None, [], False
        self.broken = set()
        self.other_sessions = []
        self.bus_stub = SimpleNamespace(
            GetSessions=lambda *_, **__: SimpleNamespace(sessions=self.other_sessions))

    def set_signal(self, name, value, timeout=None):
        super().set_signal(name, value, timeout=timeout)
        assert not (self.values.get("SledVacuum") and self.values.get("SledRelease")), "suction and blow-off together"
        if name == "FlipperVacuum" and value and name not in self.broken:
            self.values["FlipperVacuumPresent"] = True
        if name == "FlipperRelease" and value and name not in self.broken:
            self.values["FlipperVacuumPresent"] = False
        if name in ("FlipperUp", "FlipperDown") and value:
            self.values["FlipperAtUp"] = self.values["FlipperAtDown"] = False
            if name not in self.broken:
                end = "FlipperAtUp" if name == "FlipperUp" else "FlipperAtDown"
                threading.Timer(STROKE_S, self.values.update, [{end: True}]).start()

    def watch_signal(self, name):
        while not self._watch_stop.wait(0.001):
            yield self.values.get(name, False)

    def move(self, position, *_, **__):
        assert self.values["FlipperAtUp"] and not self.values.get("FlipperVacuumPresent"), "sled moved under a plate"
        self.sled_moves.append(position)
        self.arrival = (time.monotonic() + 0.2, position)

    move_profile = move

    def stop(self):
        self.stopped, self.arrival = True, None

    def get_sled_state(self, timeout=None):
        if self.arrival and time.monotonic() >= self.arrival[0]:
            self.position, self.arrival = self.arrival[1], None
        return SimpleNamespace(state=SledState.MOVING if self.arrival else SledState.IDLE,
                               position_mm=self.position, safe_torque_off=False)

    def get_sled_state_stream(self):
        while not self._watch_stop.wait(0.001):
            yield self.get_sled_state()


def do_run(machine, count=1, samples=None, **options):
    rig = handover.Rig(machine, machine, machine, SimpleNamespace(**SETTINGS), handover.RosDelay(samples, seed=1))
    results = io.StringIO()
    try:
        moments = handover.run(rig, count, results, settle_s=0.05, progress=lambda _: None, **options)
    finally:
        machine.close()
    return SimpleNamespace(rig=rig, moments=moments, results=results.getvalue().splitlines())


def test_commands_follow_the_recipe_and_the_plate_returns():
    machine = FakeMachine()
    done = do_run(machine)
    assert not done.rig.stopped
    assert machine.writes[1:10] == [
        ("FlipperDown", True), ("FlipperDown", False), ("FlipperVacuum", True), ("SledVacuum", False),
        ("SledRelease", True), ("FlipperUp", True), ("FlipperUp", False), ("SledRelease", False),
        ("FlipperDown", True)]
    assert machine.values["SledVacuum"] and not machine.values["FlipperVacuum"]
    assert machine.sled_moves == [SETTINGS["slide_scan_start_mm"], SETTINGS["slide_load_position_mm"]]


def test_blow_off_stays_open_for_its_minimum():
    [moment] = do_run(FakeMachine(), sled_moves=False).moments
    assert moment["release_closed"] - moment["release_opened"] >= SETTINGS["sled_release_min_s"]


def test_takes_as_long_as_the_application():
    # From the grip on: the wait after the down stroke depends on where it meets the 0.2 s status period.
    moments = do_run(FakeMachine(), 10, DELAYS, sled_moves=False).moments
    took = [moment["robot_commanded"] - moment["vacuum_commanded"] for moment in moments]
    measured = statistics.median(DELAYS["grip_handler_to_after_release_end_s"])
    assert statistics.median(took) == pytest.approx(measured, abs=0.03)


def test_step_after_a_stroke_waits_for_a_status_poll_that_saw_its_end():
    polls = []

    def read():
        polls.append(time.monotonic())
        return SimpleNamespace(at_down=len(polls) >= 3)
    status = handover.StationStatus(read, 0.1, handover.RosDelay())
    now = time.monotonic()
    received = status.received_when(lambda s: s.at_down, now, now + 2, lambda: None)
    status.close()
    assert polls[2] <= received < polls[2] + 0.05


@pytest.mark.parametrize("state, blocking", [
    ({"SafetyActive": False}, "safety"), ({"FlipperAtUp": False}, "flipper"),
    ({"FlipperVacuumPresent": True}, "FlipperVacuumPresent"), ({"SledRelease": True}, "SledRelease")])
def test_refuses_an_unsafe_start(state, blocking):
    machine = FakeMachine(**state)
    rig = handover.Rig(machine, machine, machine, SimpleNamespace(**SETTINGS), handover.RosDelay())
    reasons, _ = handover.refusals(rig, [])
    assert len(reasons) == 1 and blocking in reasons[0]
    assert not machine.writes


def test_refuses_while_another_client_drives_outputs():
    machine = FakeMachine()
    machine.other_sessions = [SimpleNamespace(id="application", owns=[object()])]
    rig = handover.Rig(machine, machine, machine, SimpleNamespace(**SETTINGS), handover.RosDelay())
    assert handover.refusals(rig, [])[0]
    assert not handover.refusals(rig, ["application"])[0]


def test_sled_keeps_the_plate_when_the_flipper_does_not_grip(monkeypatch):
    monkeypatch.setitem(SETTINGS, "flip_vacuum_seal_timeout_s", 0.4)
    machine = FakeMachine()
    machine.broken = {"FlipperVacuum"}
    assert do_run(machine).rig.stopped
    assert machine.values["SledVacuum"]


def test_missed_end_switch_drops_the_coil_and_stops(monkeypatch):
    monkeypatch.setitem(SETTINGS, "flip_stroke_timeout_s", 0.4)
    machine = FakeMachine()
    machine.broken = {"FlipperUp"}
    assert do_run(machine).rig.stopped
    assert machine.values["FlipperVacuum"]
    assert not any(machine.values.get(name) for name in ("FlipperUp", "FlipperDown", "SledRelease"))


def test_flipper_stays_down_when_it_does_not_let_go():
    machine = FakeMachine()
    machine.broken = {"FlipperRelease"}
    assert do_run(machine).rig.stopped
    assert machine.values["FlipperAtDown"]


def test_writes_nothing_after_losing_the_outputs():
    machine = FakeMachine()
    written = []

    def lose():
        machine.lose(total=True)
        written.append(len(machine.writes))
    threading.Timer(0.3, lose).start()
    assert do_run(machine).rig.stopped
    # At the loss one command may already be under way, with the coil drop that ends its stroke.
    assert len(machine.writes) - written[0] <= 1


def test_moving_sled_is_stopped_on_an_interrupt(monkeypatch):
    machine = FakeMachine()

    def interrupted(*_):
        raise KeyboardInterrupt
    monkeypatch.setattr(handover.Rig, "_await_sled", interrupted)
    assert do_run(machine).rig.stopped
    assert machine.stopped
