"""The machine's server on simulated devices, through its gRPC interface: what the front end adds.

Usage: python lift.py ADDRESS, with the package `ethercat_machine` of the framework installed.
"""

import sys
import threading
import time

from ethercat_machine import Rejected, axis, connect


def rejected(call):
    try:
        call()
    except Rejected as why:
        return str(why)
    raise AssertionError("it was accepted")


def until(machine, name, state, seconds=60):
    end = time.monotonic() + seconds
    while machine.read(name)[name].value != state:
        assert time.monotonic() < end, f"{name} is {machine.read(name)[name].value}, not {state}"
        time.sleep(0.02)


with connect(sys.argv[1], targets=["LightLift", "Light1", "Light2", "Sled", "SledProfile.count"]) as machine:
    value = lambda name: machine.read(name)[name].value
    time.sleep(0.5)
    print("no program:", rejected(lambda: machine.set("LightLift", axis("enable"))))

    alive = threading.Event()
    alive.set()

    def beat():
        while alive.is_set():
            machine.set("Supervision.heartbeat", not value("Supervision.heartbeat"))
            time.sleep(0.05)

    beating = threading.Thread(target=beat)
    beating.start()
    time.sleep(0.2)
    try:
        machine.set("LightLift", axis("enable"))
        until(machine, "LightLift", "not_homed")
        machine.set("LightLift", axis("home"))
        until(machine, "LightLift", "idle")
        print("homed:", value("Light1.position"), value("Light2.position"), "lift", value("LightLift.position"))
        machine.set("LightLift", axis("move_to", position=10000.0))
        until(machine, "LightLift", "idle")
        print("lift at 10000:", value("Light1.position"), value("Light2.position"))
        assert (value("LightLift.position"), value("Light1.position"), value("Light2.position")) == (10000, 10000, 12000)
        machine.set("LightLift", axis("move_to", position=15000.0))
        apart = []
        while value("LightLift") == "moving":
            both = machine.read("Light1.position", "Light2.position")
            apart.append(both["Light2.position"].value - both["Light1.position"].value)
        print("moving level, apart by", min(apart), "to", max(apart))
        assert min(apart) == max(apart) == 2000
        print("above 76 mm:", rejected(lambda: machine.set("LightLift", axis("move_to", position=76000.1))))
        machine.set("Light1", axis("move_to", position=14000.0))
        until(machine, "Light1", "idle")
        assert value("Light2.position") == 17000
        print("one alone: lift reads", value("LightLift.position"), "with Light2 at", value("Light2.position"))

        machine.set("Sled", axis("enable"))
        until(machine, "Sled", "not_homed")
        print("sled, flipper not up:", rejected(lambda: machine.set("Sled", axis("home"))))
        machine.set("SledFlipperProtection.bypass", True)
        machine.set("Sled", axis("home"))
        until(machine, "Sled", "idle")
        machine.command([
            ("Sled.move_speed", 500.0), ("SledProfile.at_1", 300.0), ("SledProfile.speed_1", 100.0),
            ("SledProfile.count", 1), ("Sled", axis("move_to", position=400.0)),
        ])
        until(machine, "Sled", "idle")
        assert abs(value("Sled.position") - 400) <= 0.248 and not value("SledProfile.failed")
        print("sled at", value("Sled.position"))

        machine.set("LightLift", axis("move_to", position=70000.0))
        time.sleep(1)
    finally:
        alive.clear()
        beating.join()
    until(machine, "LightLift", "idle", 5)
    print("programs gone: lift stands at", value("LightLift.position"), "bypass", value("SledFlipperProtection.bypass"))
    assert value("LightLift.position") < 30000
