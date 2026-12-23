#!/bin/bash
# Measure the ROS delays of the hand-over on this PC: ./run.sh [runs]. No network, no machine.
set -e
here=$(cd "$(dirname "$0")" && pwd)
image=cboost-c-nas:5100/polymx-qc:0.1.0-rc3
logs=$(mktemp -d); chmod 777 "$logs"
docker run --rm --network none --shm-size 1g --ulimit memlock=-1 -v "$here:/measure:ro" -v "$logs:/logs" "$image" bash -c "
  ros2 run polymx_qc_app flip_controller --ros-args -p simulate:=true -p prepared_station_waits:=true >/logs/flip.log 2>&1 &
  ros2 run polymx_qc_app slide_controller --ros-args -p simulate:=true >/logs/slide.log 2>&1 &
  sleep 5
  python3 /measure/driver.py ${1:-100} >/logs/machine.log 2>&1"
python3 "$here/collect.py" "$logs" "$image" > "$here/delays.json"
echo "logs: $logs"
