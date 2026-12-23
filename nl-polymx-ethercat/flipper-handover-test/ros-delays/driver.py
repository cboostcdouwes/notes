"""Run the deployed recipe's hand-over steps through the application's own engine and gateway.

Runs in the release image, against its flip_controller and slide_controller in simulation; see run.sh.
"""
import os
import sys
import threading
import time

import rclpy
import yaml
from nl_cboost_orchestrator_ros2.driver.qos import status_qos
from nl_cboost_orchestrator_ros2.host import OrchestratorHost
from nl_cboost_orchestrator_ros2.mapping import load_interface_map
from orchestrator.model import compile_recipe
from polymx_qc_msgs.msg import RobotStatus
from rclpy.executors import MultiThreadedExecutor
from rclpy.node import Node

CONFIG = "/opt/app/share/polymx_qc_app/config/"
STATIONS = ("flip_controller", "slide_controller")


def step(name, target, command):
    return dict(step=name, timeout_ms=9000, actions=[dict(target=target, command=command)])


steps = yaml.safe_load(open(CONFIG + "recipe_stack_camera_inspection.yaml"))["sequences"]["EXECUTING"]
names = [s["step"] for s in steps]
handover = steps[names.index("flip_lower"):names.index("end_slide_release_to_flip") + 1]
for s in handover:
    s.pop("on_failure"), s.pop("on_timeout")
sequence = [step("sled_grip", "slide_controller", "vacuum_on"), *handover,
            step("flipper_let_go", "flip_controller", "vacuum_off")]
recipe = compile_recipe(yaml.safe_dump(
    dict(scheme_version="1.0", name="handover", sequences=dict(EXECUTING=sequence))))
interfaces = yaml.safe_load(open(CONFIG + "interface_map.yaml"))
interfaces["targets"] = {name: interfaces["targets"][name] for name in STATIONS}

rclpy.init()
node = Node("handover_machine")
robot = node.create_publisher(RobotStatus, "/robot_controller/status", status_qos())
node.create_timer(0.1, lambda: robot.publish(RobotStatus(in_safe_zone=True)))
state = dict(left=int(sys.argv[1]), start=True)


def done(_result):
    state["left"] -= 1
    state["start"] = True


def fault(problem):
    print(f"fault: {problem}", flush=True)
    os._exit(1)


host = OrchestratorHost(node, recipe=recipe, interface_map=load_interface_map(yaml.safe_dump(interfaces)),
                        on_sequence_done=done, on_fault=fault, autostart=False)


def start_next():
    if state["start"]:
        if not state["left"]:
            os._exit(0)
        state["start"] = False
        host.run()


time.sleep(3)
# Not a multiple of the nodes' 0.2 s status period, so the runs meet it in every phase.
node.create_timer(0.137, start_next, callback_group=host.callback_group)
executor = MultiThreadedExecutor(num_threads=6)
executor.add_node(node)
executor.spin()
