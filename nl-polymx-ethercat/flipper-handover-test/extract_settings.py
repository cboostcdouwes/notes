"""Write settings.json from the deployed application's own files.

    python3 extract_settings.py <nl-polymx-automated-qc checkout>     (needs PyYAML)
"""
import json
import re
import subprocess
import sys
from pathlib import Path

import yaml

LAUNCH_ARGUMENTS = (
    "flip_stroke_timeout_s", "flip_vacuum_seal_timeout_s", "flip_vacuum_settle_s", "flip_vacuum_seal_poll_s",
    "flip_vacuum_debounce_blank_s", "flip_vacuum_debounce_reads", "flip_valve_dwell_s", "flip_rpc_timeout_s",
    "slide_rpc_timeout_s", "slide_release_confirm_timeout_s", "slide_scan_start_mm", "slide_load_position_mm",
    "slide_load_tolerance_mm", "slide_fast_speed_mm_s", "slide_slow_speed_mm_s", "slide_slow_start_mm",
    "slide_slow_end_mm", "slide_profile_accel_mm_s2")


def found(pattern, text, what):
    values = set(re.findall(pattern, text))
    if len(values) != 1:
        raise SystemExit(f"{what}: expected one value, found {sorted(values)}")
    return json.loads(values.pop())


def main(machine: Path) -> None:
    app = machine / "nl-polymx-aqc-application"
    package = app / "source/polymx_qc_app"
    release = (machine / "flexcompose.release.yaml").read_text()
    launch = (package / "launch/polymx_qc.launch.py").read_text()
    flip = (package / "polymx_qc_app/flip_controller/node.py").read_text()
    slide = (package / "polymx_qc_app/slide_controller/node.py").read_text()
    window = (package / "polymx_qc_app/slide_controller/scan_window.py").read_text()

    settings = {}
    for name in LAUNCH_ARGUMENTS:
        deployed = re.findall(rf"^\s*- {name}:=(\S+)", release, re.M)
        settings[name] = json.loads(deployed[0]) if deployed else found(
            rf"DeclareLaunchArgument\('{name}', default_value='([^']+)'", launch, name)
    if settings["slide_release_confirm_timeout_s"]:
        raise SystemExit("release_begin now waits for the sled's vacuum switch; handover.py does not")

    number = r"([\d.]+)"
    status_timer = rf"create_timer\(\s*{number}, self\._refresh_status"
    settings["flipper_status_period_s"] = found(status_timer, flip, "flipper status period")
    settings["sled_status_period_s"] = found(status_timer, slide, "sled status period")
    settings["flipper_wait_step_s"] = found(rf"_CANCEL_POLL_S = {number}", flip, "_CANCEL_POLL_S")
    settings["read_timeout_floor_s"] = found(rf"_READ_TIMEOUT_S = {number}", flip, "_READ_TIMEOUT_S")
    settings["sled_release_wait_step_s"] = found(rf"_cycle_cancel\.wait\(min\({number}, remaining", slide, "release step")
    settings["sled_return_poll_s"] = found(rf"SCAN_POLL_S = {number}", window, "SCAN_POLL_S")

    recipe = yaml.safe_load((package / "config/recipe_stack_camera_inspection.yaml").read_text())
    [release_step] = [s for s in recipe["sequences"]["EXECUTING"] if s["step"] == "slide_release_to_flip"]
    settings.update({f"sled_{k}": v for k, v in release_step["actions"][0]["params"].items()})

    commit = subprocess.check_output(["git", "-C", app, "rev-parse", "HEAD"], text=True).strip()
    target = Path(__file__).with_name("settings.json")
    target.write_text(json.dumps(dict(application_commit=commit, **settings), indent=1) + "\n")


main(Path(sys.argv[1]))
