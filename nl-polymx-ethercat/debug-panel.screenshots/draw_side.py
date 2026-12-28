"""Writes the PolyMX example schematic: the earlier side view, with the lengths the sources give. Run with -I."""
import re
import sys
import tomllib
from pathlib import Path

ROOT = Path("/home/cboost/Cboost/PolyMX-QC")
axis = tomllib.loads((ROOT / "nl-polymx-ethercat/config/axis.toml").read_text())
lift = tomllib.loads((ROOT / "nl-polymx-ethercat/config/light-lift.toml").read_text())
release = (ROOT / "nl-polymx-automated-qc/flexcompose.release.yaml").read_text()
setting = lambda name: float(re.search(rf"- {name}:=([0-9.]+)", release)[1])

TRAVEL = axis["max_travel_mm"]
LIFT = (lift["max_above_home_um"] - lift["min_above_home_um"]) / 1000
SCAN = (setting("slide_scan_window_start_mm"), setting("slide_scan_window_end_mm"))

# nl-polymx-gazebo-spike/layout.py, in BASE, millimetres.
DROP_X = 992.285            # the carriage's centre at the load end (the taught Drop)
LOAD_POSITION = 1206        # the sled position of the load end (SFH-01)
PLATE_LENGTH = 670          # SFH-08
CARRIAGE_TOP_Z = -427.2     # SFH-05
HINGE_X, HINGE_Z = 1346.652, -397.426   # SFH-01
FACE_Z = (-349.624, 252.296)            # the raised paddle's face, SFH-01
CUP_FACE_X, BACK_X = 1322.7, 1432.0     # raised: cup faces (SFH-03), the paddle's back

MM = 0.4                    # drawing units per millimetre, along the rail and upwards
X0, TOP, RAIL = 230, 330, 360   # sled position 0; the carriage's top; the rail's line
r = lambda v: round(v, 1)
X = lambda position: r(X0 + MM * position)
at = lambda base_x: LOAD_POSITION - (base_x - DROP_X)   # the sled position a BASE x lies at
UP = lambda z: r(TOP - MM * (z - CARRIAGE_TOP_Z))       # the drawing's y of a BASE z

half = PLATE_LENGTH / 2
paddle = (FACE_Z[0] - HINGE_Z, FACE_Z[1] - HINGE_Z)     # the face, from the hinge outwards
lowered = (at(HINGE_X - paddle[0]), at(HINGE_X - paddle[1]))
raised = (at(BACK_X), at(CUP_FACE_X))
hinge = (X(at(HINGE_X)), UP(HINGE_Z))
lift_px = r(MM * LIFT)
BAR = 100                   # a bar light's length as drawn; no source gives it
TOP_LIGHTS_ABOVE = 1000     # the top lights above the lift, as the machine's owner stated ("about 1m")
top_lights_y = UP(FACE_Z[1])     # drawn at the raised flipper's top, lower than they are, to save height

out = f'''<?xml version="1.0" encoding="UTF-8"?>
<!-- The PolyMX machine for the debug panel's schematic view: the sled's rail from the side, with
     the lights at the start of its travel, the scan window along it, and the flipper at the load
     end. A schematic: the relative places are the machine's, the sizes are not (the machine's
     owner, 2026-12-28: "as long as the relative positions are correct").

     Where things are, as the owner stated them:
     - the two light lifts stand at the sides of the sled at the start of its travel, each moving
       a bar light beside the plate up and down; from the side the two coincide, so they are drawn
       end to end;
     - the top lights are the same bar lights, above the lift and aimed at the middle of the plate
       across the lane, which this view does not show;
     - the flipper is at the end of the sled's travel; lowered, it lies on the middle of the
       carriage when the sled is at the end;
     - the barcode laser is slightly behind the flipper's joint.

     The boxes under the rail hold the signals that have no place in this view. -->
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1000 716" font-family="system-ui, sans-serif" font-size="12"
     fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
  <style>
    .label {{ fill: currentColor; stroke: none; }}
    .small {{ font-size: 10px; opacity: .7; }}
    .head {{ font-size: 11px; font-weight: 700; letter-spacing: .08em; opacity: .6; }}
    .value {{ fill: currentColor; stroke: none; font-family: ui-monospace, monospace; font-size: 12px; }}
    .frame {{ opacity: .35; }}
    .zone {{ stroke: none; fill: currentColor; opacity: .22; }}
    .lamp, .sensor, .valve {{ stroke: currentColor; stroke-width: 1; }}
    .paddle {{ fill-opacity: .3; }}
    .paddle[data-level="off"] {{ fill: none; }}
  </style>

  <!-- The sled's travel: position 0 at the left, the load end at the right. -->
  <line x1="{X(0)}" y1="{RAIL}" x2="{X(TRAVEL)}" y2="{RAIL}" stroke-width="3"/>
  <line x1="{X(0)}" y1="{RAIL - 8}" x2="{X(0)}" y2="{RAIL + 10}"/>
  <line x1="{X(TRAVEL)}" y1="{RAIL - 8}" x2="{X(TRAVEL)}" y2="{RAIL + 10}"/>
  <text class="label small" x="{X(0)}" y="{RAIL + 24}" text-anchor="middle">start</text>
  <text class="label small" x="{X(TRAVEL)}" y="{RAIL + 24}" text-anchor="middle">load end</text>
  <rect class="zone" x="{X(SCAN[0])}" y="{RAIL + 32}" width="{r(MM * (SCAN[1] - SCAN[0]))}" height="8"/>
  <text class="label small" x="{X(SCAN[0]) - 6}" y="{RAIL + 40}" text-anchor="end">scan window</text>

  <!-- The flipper at the load end: its paddle lowered onto the sled, and raised. -->
  <rect class="paddle" data-target="FlipperAtDown" x="{X(lowered[0])}" y="{r(hinge[1] - 5)}" width="{r(X(lowered[1]) - X(lowered[0]))}" height="10" stroke-dasharray="5 4"/>
  <rect class="paddle" data-target="FlipperAtUp" x="{X(raised[0])}" y="{UP(FACE_Z[1])}" width="{r(X(raised[1]) - X(raised[0]))}" height="{r(MM * (FACE_Z[1] - FACE_Z[0]))}"/>
  <circle cx="{hinge[0]}" cy="{hinge[1]}" r="4" fill="currentColor"/>
  <!-- The barcode laser, slightly behind the flipper's joint: its housing, and its beam down to
       the sled's lane. -->
  <rect class="lamp" data-target="BarcodeLaser" x="{r(X(raised[0]) - 40)}" y="{r(hinge[1] - 44)}" width="20" height="12" rx="2"/>
  <rect class="lamp" data-target="BarcodeLaser" x="{r(X(raised[0]) - 31)}" y="{r(hinge[1] - 30)}" width="2" height="{r(RAIL - hinge[1] + 24)}" stroke-width=".6"/>
  <text class="label small" x="{r(X(raised[0]) - 46)}" y="{r(hinge[1] - 34)}" text-anchor="end">barcode laser</text>
  <text class="label head" x="{r(X(raised[1]) + 12)}" y="64">FLIPPER</text>
  <text class="label small" x="{r(X(raised[1]) + 12)}" y="80">raised (at up)</text>
  <text class="label small" x="{X(lowered[1])}" y="{r(hinge[1] - 12)}" text-anchor="end">lowered (at down)</text>

  <!-- The light lift at the start of the travel: a bar light at each side of the sled, moved
       up and down beside the plate. -->
  <line class="frame" x1="{X0}" y1="{r(TOP - lift_px - 16)}" x2="{X0}" y2="{TOP - 2}" stroke-width="3"/>
  <rect data-target="Light1" data-travel="0 -{lift_px}" x="{X0 - BAR - 3}" y="{TOP - 10}" width="{BAR}" height="7" rx="2" stroke-width="2.5"/>
  <rect data-target="Light2" data-travel="0 -{lift_px}" x="{X0 + 3}" y="{TOP - 10}" width="{BAR}" height="7" rx="2" stroke-width="2.5"/>
  <text class="label" x="{X0 - 10}" y="{r(TOP - lift_px - 44)}" text-anchor="end">Light1</text>
  <text class="value" x="{X0 - 10}" y="{r(TOP - lift_px - 26)}" text-anchor="end" data-target="Light1.position">—</text>
  <text class="label" x="{X0 + 10}" y="{r(TOP - lift_px - 44)}">Light2</text>
  <text class="value" x="{X0 + 10}" y="{r(TOP - lift_px - 26)}" data-target="Light2.position">—</text>

  <!-- The top lights: bar lights as on the lift, about {TOP_LIGHTS_ABOVE} mm above it; drawn lower,
       so that the drawing stays as high as it was. They are aimed at the middle of the plate across
       the lane, which a view from the side does not show. -->
  <rect data-target="VisionLightTopEnable" x="{X0 - BAR - 3}" y="{top_lights_y}" width="{BAR}" height="7" rx="2" stroke-width="2.5"/>
  <rect data-target="VisionLightTopEnable" x="{X0 + 3}" y="{top_lights_y}" width="{BAR}" height="7" rx="2" stroke-width="2.5"/>
  <text class="label small" x="{X0 + BAR + 14}" y="{top_lights_y + 8}">top lights</text>

  <!-- The sled, as long as the plate it carries. Drawn at position 0. -->
  <g data-target="Sled" data-travel="{r(MM * TRAVEL)} 0" stroke-width="2.5">
    <rect x="{X(-half)}" y="{TOP}" width="{r(MM * PLATE_LENGTH)}" height="{RAIL - TOP - 2}" rx="4"/>
    <circle class="valve" data-target="SledVacuum" cx="{X0 - 100}" cy="{TOP + 14}" r="7"/>
    <circle class="valve" data-target="SledRelease" cx="{X0 - 80}" cy="{TOP + 14}" r="7"/>
    <rect class="sensor" data-target="SledVacuumPresent" x="{X0 - 66}" y="{TOP + 7}" width="14" height="14"/>
    <text class="label small" x="{X0 - 42}" y="{TOP + 18}">sled: vacuum · release · present</text>
  </g>
  <text class="label" x="60" y="438">position</text>
  <text class="value" x="120" y="438" data-target="Sled.position">—</text>
  <text class="label" x="260" y="438">speed</text>
  <text class="value" x="304" y="438" data-target="Sled.speed">—</text>
  <path data-target="Sled.drive_fault" d="M440 440 l9 -16 l9 16 z" stroke-width="1"/>
  <text class="label small" x="464" y="438">drive fault</text>
'''

# The boxes of the earlier drawing, as they were, under the rail.
D = 215
out += f'''
  <!-- The distance sensors, as the numbers they read. -->
  <text class="label head" x="20" y="{262 + D}">DISTANCE SENSORS</text>
  <rect class="frame" x="20" y="{274 + D}" width="210" height="76" rx="6"/>'''
for n in range(3):
    y = 296 + 20 * n + D
    out += f'''
  <text class="label" x="34" y="{y}">Distance{n}</text><text class="value" x="130" y="{y}" data-target="Distance{n}">—</text>
  <path data-target="Distance{n}.out_of_operation" d="M200 {y + 2} l7 -12 l7 12 z" stroke-width="1"/>'''
out += f'''

  <!-- The flipper: two valves, two end sensors, its vacuum. -->
  <text class="label head" x="260" y="{262 + D}">FLIPPER</text>
  <rect class="frame" x="260" y="{274 + D}" width="240" height="76" rx="6"/>
  <circle class="valve" data-target="FlipperUp" cx="282" cy="{296 + D}" r="7"/><text class="label" x="296" y="{300 + D}">up</text>
  <circle class="valve" data-target="FlipperDown" cx="282" cy="{328 + D}" r="7"/><text class="label" x="296" y="{332 + D}">down</text>
  <rect class="sensor" data-target="FlipperAtUp" x="340" y="{289 + D}" width="14" height="14"/><text class="label" x="360" y="{300 + D}">at up</text>
  <rect class="sensor" data-target="FlipperAtDown" x="340" y="{321 + D}" width="14" height="14"/><text class="label" x="360" y="{332 + D}">at down</text>
  <circle class="valve" data-target="FlipperVacuum" cx="422" cy="{296 + D}" r="7"/><text class="label" x="436" y="{300 + D}">vacuum</text>
  <rect class="sensor" data-target="FlipperVacuumPresent" x="415" y="{321 + D}" width="14" height="14"/><text class="label" x="436" y="{332 + D}">present</text>

  <!-- The robot's gripper. -->
  <text class="label head" x="510" y="{262 + D}">ROBOT GRIPPER</text>
  <rect class="frame" x="510" y="{274 + D}" width="230" height="76" rx="6"/>
  <circle class="valve" data-target="RobotVacuum" cx="532" cy="{296 + D}" r="7"/><text class="label" x="546" y="{300 + D}">vacuum</text>
  <circle class="valve" data-target="RobotRelease" cx="532" cy="{328 + D}" r="7"/><text class="label" x="546" y="{332 + D}">release</text>
  <rect class="sensor" data-target="RobotVacuumPresent" x="620" y="{289 + D}" width="14" height="14"/><text class="label" x="640" y="{300 + D}">present</text>
  <rect class="sensor" data-target="RobotGripperPressed" x="620" y="{321 + D}" width="14" height="14"/><text class="label" x="640" y="{332 + D}">pressed</text>

  <!-- The vision lights' brightness, and their enables. -->
  <text class="label head" x="770" y="{262 + D}">VISION LIGHTS</text>
  <rect class="frame" x="770" y="{274 + D}" width="210" height="76" rx="6"/>
  <circle class="valve" data-target="VisionLightTopEnable" cx="790" cy="{296 + D}" r="7"/><text class="label" x="804" y="{300 + D}">top</text>
  <text class="value" x="870" y="{300 + D}" data-target="VisionLightTop">—</text>
  <circle class="valve" data-target="VisionLightSideEnable" cx="790" cy="{328 + D}" r="7"/><text class="label" x="804" y="{332 + D}">side</text>
  <text class="value" x="870" y="{332 + D}" data-target="VisionLightSide">—</text>

  <!-- The pallet places. -->
  <text class="label head" x="20" y="{398 + D}">PALLET AT</text>'''
for n, letter in enumerate("ABCD"):
    x = 20 + 52 * n
    out += f'''
  <rect class="sensor" data-target="PalletAt{letter}" x="{x}" y="{410 + D}" width="40" height="40" rx="3"/><text class="label" x="{x + 20}" y="{468 + D}" text-anchor="middle">{letter}</text>'''
out += f'''

  <!-- The operator's panel: three buttons and three lamps. -->
  <text class="label head" x="260" y="{398 + D}">OPERATOR PANEL</text>
  <rect class="frame" x="260" y="{410 + D}" width="320" height="76" rx="6"/>
  <rect class="sensor" data-target="Start" x="278" y="{424 + D}" width="22" height="22" rx="3"/><text class="label" x="289" y="{466 + D}" text-anchor="middle">Start</text>
  <rect class="sensor" data-target="Stop" x="328" y="{424 + D}" width="22" height="22" rx="3"/><text class="label" x="339" y="{466 + D}" text-anchor="middle">Stop</text>
  <rect class="sensor" data-target="Reset" x="378" y="{424 + D}" width="22" height="22" rx="3"/><text class="label" x="389" y="{466 + D}" text-anchor="middle">Reset</text>
  <circle class="lamp" data-target="Green" cx="452" cy="{435 + D}" r="11"/><text class="label" x="452" y="{466 + D}" text-anchor="middle">Green</text>
  <circle class="lamp" data-target="Yellow" cx="500" cy="{435 + D}" r="11"/><text class="label" x="500" y="{466 + D}" text-anchor="middle">Yellow</text>
  <circle class="lamp" data-target="Red" cx="548" cy="{435 + D}" r="11"/><text class="label" x="548" y="{466 + D}" text-anchor="middle">Red</text>

  <!-- Safety: two of its signals, and the door's function block by its state. -->
  <text class="label head" x="610" y="{398 + D}">SAFETY</text>
  <rect class="frame" x="610" y="{410 + D}" width="370" height="76" rx="6"/>
  <circle class="lamp" data-target="SafetyActive" cx="632" cy="{448 + D}" r="8"/><text class="label" x="646" y="{452 + D}">active</text>
  <circle class="lamp" data-target="SafetyDoorClosed" cx="712" cy="{448 + D}" r="8"/><text class="label" x="726" y="{452 + D}">door closed</text>
  <rect data-target="FB_Door" x="820" y="{432 + D}" width="140" height="32" rx="4" stroke-width="2.5"/>
  <text class="label" x="890" y="{452 + D}" text-anchor="middle">door block</text>
</svg>
'''
Path(sys.argv[1]).write_text(out)
print("hinge at sled position", r(at(HINGE_X)), "lowered", [r(v) for v in lowered], "raised", [r(v) for v in raised], "paddle", [r(v) for v in paddle], "lift px", lift_px)
