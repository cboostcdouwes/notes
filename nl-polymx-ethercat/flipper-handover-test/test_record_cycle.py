"""Run from this folder with nl-polymx-ethercat's client: <client>/.venv/bin/python -m pytest, PYTHONPATH=<client>."""
import threading
import time
from concurrent import futures

import grpc
import pytest
from ethercat_client import distancesensor_pb2, distancesensor_pb2_grpc, signal_pb2, signal_pb2_grpc
from ethercat_client import sled_pb2, sled_pb2_grpc

import record_cycle


def change(at, signal, value, first=False):
    return {"at": at, "signal": signal, "value": value, "first": first}


UP_STROKE = [change(1.0, "FlipperUp", True), change(1.1, "FlipperAtDown", False), change(1.9, "FlipperAtUp", True)]


def test_a_stroke_is_timed_from_its_command_and_from_its_switch():
    times = record_cycle.durations(UP_STROKE)
    assert times["up: command to end switch"] == pytest.approx([0.9])
    assert times["up: switch to switch"] == pytest.approx([0.8])


def test_no_time_spans_a_gap():
    times = record_cycle.durations([*UP_STROKE, {"at": 1.5, "reason": "UNAVAILABLE"}])
    assert not any(times.values())


def test_a_state_found_at_the_start_is_no_change():
    assert not any(record_cycle.durations([change(1.0, "FlipperUp", True, first=True), *UP_STROKE[2:]]).values())


def test_a_reversed_stroke_is_not_timed():
    reversed_stroke = [UP_STROKE[0], change(1.2, "FlipperDown", True), UP_STROKE[2]]
    assert not record_cycle.durations(reversed_stroke)["up: command to end switch"]


def test_the_sled_is_recorded_only_when_it_starts_and_stops():
    speeds = [0, 0, 100, 480, 1000, 0, 0]
    last, changes = None, []
    for position, speed in enumerate(speeds):
        message = sled_pb2.GetStateResponse(speed_mm_s=speed, position_mm=position)
        if (found := record_cycle.sled_change(message, last)) is not None:
            last = found
            changes.append((found["value"], found["position_mm"]))
    assert changes == [(False, 0), (True, 2), (False, 5)]


def test_a_distance_is_recorded_when_it_has_moved_a_step_or_becomes_unusable():
    change = record_cycle.distance_change(0, 3)
    reading = distancesensor_pb2.GetDistanceResponse
    last = change(reading(valid=True, measurement=2220), None)
    assert last["value"] == 2220
    assert change(reading(valid=True, measurement=2222), last) is None
    assert change(reading(valid=True, measurement=2223), last)["value"] == 2223
    assert change(reading(valid=False), last)["value"] is None


class Machine(signal_pb2_grpc.SignalServicer, sled_pb2_grpc.SledServicer, distancesensor_pb2_grpc.DistanceSensorServicer):
    INPUTS = {"FlipperAtUp": "Flipper", "RobotGripperPressed": "Robot gripper", "SafetyDoorClosed": "Safety"}
    OUTPUTS = {"FlipperUp": "Flipper", "RobotVacuum": "Robot gripper", "Green": "Operator panel"}

    def __init__(self):
        self.values = dict.fromkeys((*self.INPUTS, *self.OUTPUTS), False)

    def Describe(self, request, context):
        return signal_pb2.Description(signals=[
            signal_pb2.SignalInfo(name=name, group=group, direction=direction)
            for names, direction in ((self.INPUTS, signal_pb2.Input), (self.OUTPUTS, signal_pb2.Output))
            for name, group in names.items()])

    def GetStateChange(self, request, context):
        yield sled_pb2.GetStateResponse(position_mm=1206)
        while context.is_active():
            time.sleep(0.01)

    def GetDistanceChange(self, request, context):
        yield distancesensor_pb2.GetDistanceResponse(valid=True, measurement=2220)
        while context.is_active():
            time.sleep(0.01)

    def Get(self, request, context):
        return signal_pb2.Value(name=request.name, state=self.values[request.name])

    def Watch(self, request, context):
        last = None
        while context.is_active():
            if (state := self.values[request.name]) != last:
                last = state
                yield signal_pb2.Value(name=request.name, state=state)
            time.sleep(0.002)


def test_recording_only_reads_and_times_a_stroke(tmp_path):
    called = set()

    class Calls(grpc.ServerInterceptor):
        def intercept_service(self, proceed, details):
            called.add(details.method)
            return proceed(details)

    machine, stop, path = Machine(), threading.Event(), tmp_path / "recording.jsonl"
    server = grpc.server(futures.ThreadPoolExecutor(16), interceptors=[Calls()])
    signal_pb2_grpc.add_SignalServicer_to_server(machine, server)
    sled_pb2_grpc.add_SledServicer_to_server(machine, server)
    distancesensor_pb2_grpc.add_DistanceSensorServicer_to_server(machine, server)
    port = server.add_insecure_port("127.0.0.1:0")
    server.start()
    recorder = threading.Thread(target=record_cycle.record,
                                args=(f"127.0.0.1:{port}", path, 0.02, 3, stop, lambda *_: None))
    recorder.start()
    time.sleep(0.5)
    machine.values["FlipperUp"] = True
    time.sleep(0.3)
    machine.values["FlipperAtUp"] = True
    time.sleep(0.2)
    stop.set()
    recorder.join(5)
    server.stop(0)
    entries = record_cycle.read(path)
    assert record_cycle.durations(entries)["up: command to end switch"] == pytest.approx([0.3], abs=0.04)
    assert {entry["signal"] for entry in entries} == {
        "FlipperAtUp", "RobotGripperPressed", "FlipperUp", "RobotVacuum", "SledMoving",
        "Distance0", "Distance1", "Distance2"}
    assert called == {"/Signal.Signal/Describe", "/Signal.Signal/Get", "/Signal.Signal/Watch",
                      "/Sled.Sled/GetStateChange", "/DistanceSensor.DistanceSensor/GetDistanceChange"}
