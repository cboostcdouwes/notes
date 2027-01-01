# The machine

A cell that inspects large plates. A robot puts a plate on a sled, the sled carries it past cameras and a laser
scanner, and a flipper turns it over. This is what the mechanical engineer, the electrician and the safety engineer know
of it. All signal, axis and rule names in **bold** or in the tables are fixed: other programs use them.

## The EtherCAT devices, in the order of the cable

| Place on the cable | Device | For |
|---|---|---|
| 1st | Beckhoff EK1100 coupler | |
| 2nd | Beckhoff EL1008 | Buttons, vacuum, flipper end switches |
| 3rd | Beckhoff EL1008 | Robot gripper, UPS |
| 4th | Beckhoff EL2008 | Lamps, flipper, sled vacuum |
| 5th | Beckhoff EL2008 | Robot vacuum, lights, laser |
| 6th | Beckhoff EL2008 | Nothing is wired to it |
| 7th | Beckhoff EL4002 | Brightness of the light bars |
| 8th | Beckhoff EL6224 | Three distance sensors |
| 9th | Beckhoff EL1084 | Pallet sensors |
| 10th | Beckhoff EK1960 (reports itself as EK1960-0000) | Safety controller |
| 11th | ECOMODUL two-axis stepper drive | The two lights |
| 12th | iX7NH servo drive | The sled |

The cycle is 10 ms.

## Digital and analog wiring

Terminal points are as printed on the terminals, which count from 1. The heading is how an operator's display groups them.

| Device | Point | Name | Heading | What it is |
|---|---|---|---|---|
| 2nd | 1 | Start | Operator panel | Push button, normally open |
| 2nd | 2 | Stop | Operator panel | Push button, normally open. Stops to idle; no emergency stop |
| 2nd | 3 | Reset | Operator panel | Push button, normally open |
| 2nd | 4 | RobotVacuumPresent | Robot gripper | Vacuum switch |
| 2nd | 5 | FlipperVacuumPresent | Flipper | Vacuum switch |
| 2nd | 6 | SledVacuumPresent | Sled vacuum | Vacuum switch |
| 2nd | 7 | FlipperAtUp | Flipper | End switch, on when the flipper is up |
| 2nd | 8 | FlipperAtDown | Flipper | End switch, on when the flipper is down |
| 3rd | 1 | RobotGripperPressed | Robot gripper | Contact, normally closed: it opens when the gripper is pressed |
| 3rd | 8 | UPSBatteryFail | UPS | On when the UPS reports a bad battery |
| 4th | 1 | Red | Operator panel | Lamp |
| 4th | 2 | Yellow | Operator panel | Lamp |
| 4th | 3 | Green | Operator panel | Lamp |
| 4th | 4 | FlipperUp | Flipper | Valve that moves the flipper up |
| 4th | 5 | FlipperDown | Flipper | Valve that moves the flipper down |
| 4th | 6 | FlipperVacuum | Flipper | Valve: suction, holds the plate |
| 4th | 7 | FlipperRelease | Flipper | Valve: blows the plate off |
| 4th | 8 | SledVacuum | Sled vacuum | Valve: suction, holds the plate |
| 5th | 1 | RobotVacuum | Robot gripper | Valve: suction, holds the plate |
| 5th | 2 | RobotRelease | Robot gripper | Valve: blows the plate off |
| 5th | 3 | SledRelease | Sled vacuum | Valve: blows the plate off |
| 5th | 4 | StartButtonLight | Operator panel | Lamp in the button |
| 5th | 5 | VisionLightTopEnable | Vision | Switches the top light bar on |
| 5th | 6 | VisionLightSideEnable | Vision | Switches the side light bar on |
| 5th | 7 | ResetButtonLight | Operator panel | Lamp in the button |
| 5th | 8 | BarcodeLaser | Barcode | Laser of the barcode reader |
| 7th | 1 | VisionLightTop | Vision | Brightness of the top bar, 0-10 V |
| 7th | 2 | VisionLightSide | Vision | Brightness of the side bar, 0-10 V |
| 9th | 1 | PalletAtA | Pallet | On is a pallet present |
| 9th | 2 | PalletAtC | Pallet | On is a pallet present |
| 9th | 3 | PalletAtD | Pallet | On is a pallet present |
| 9th | 4 | PalletAtB | Pallet | On is a pallet present |

The light bars dim as the voltage rises: 100 % at 0 V, 35 % at 10 V, in a straight line. Programs set the brightness in
percent.

On ports 1, 2 and 3 of the EL6224 is a Micro-Epsilon ILR1040 each: **Distance0**, **Distance1** and **Distance2**, under
the heading "Distance sensors".

## The safety controller

Everything under the heading "Safety". The safety project exchanges 40 bits to the server and 8 bits from it. A safety
function that trips keeps nothing by itself; when **SafetyActive** falls, people want to know afterwards which safety
function was tripped at that moment.

Bits to the server, counted from 0:

0 SafetyActive, 1 SafetyRestartPossible, 2 SafetyEthercatSafeEcho, 3 SafetyEstop1Ok, 4 SafetyEstop2Ok, 5 SafetyEstop3Ok,
6 SafetyEstop4Ok, 7 SafetyRobotEstopOk, 8 SafetyLightCurtainClear, 9 SafetyDoorClosed, 10 SafetyEdmClosed,
11 SafetyDumpValveSensorE, 12 SafetyDumpValveSensor2, 13 SafetyReset1Pressed, 14 SafetyReset2Pressed,
15 SafetyEstop1Fault, 16 SafetyEstop2Fault, 17 SafetyEstop3Fault, 18 SafetyEstop4Fault, 19 SafetyRobotEstopFault,
20 SafetyLightCurtainFault, 21 SafetyDoorFault, 22 SafetyDumpValveFault, 23 SafetyResetStep1Done,
24 SafetyResetLightCurtainPassed, 25 SafetyResetWindowExpired, 26 SafetyDumpValveTestRunning,
27 SafetyDumpValveTestPassed, 28 SafetyDumpValveTestFailed, 29 SafetyDoorLocked, 30 SafetyDoorLockCommanded,
31 SafetyDoorUnlockDelayRunning, 32 SafetyDoorLockFault.

Bits from the server, counted from 0: 0 SafetyErrorAcknowledge, 1 SafetyEthercatSafe (the safety logic stops the cell
while it is off), 2 SafetyDumpValveTest.

The project's safety functions, each with the objects its state and its diagnosis are in:

| Name | State | Diagnosis |
|---|---|---|
| FB_EStop_S11 | F188:0F | F18C:0F |
| FB_EStop_S12 | F188:10 | F18C:10 |
| FB_EStop_S15 | F188:11 | F18C:11 |
| FB_EStop_S16 | F188:12 | F18C:12 |
| FB_EStop_Robot | F188:13 | F18C:13 |
| FB_LightCurtain | F188:14 | F18C:14 |
| FB_Door | F188:15 | F18C:15 |

## The sled (**Sled**, heading "Sled")

- On the iX7NH. Programs command it in millimeters. The encoder gives 40330 pulses per millimeter, counting up away from the
  start of the travel.
- The travel is 1207 mm from stopper to stopper. The sled must be sent no nearer than 5 mm to the stopper at the start and
  1 mm to the one at the end: one sent onto a stopper goes on pushing against it.
- There is no switch. It finds its reference by driving against the stopper at the start, which is position 0: the stopper
  is found when the torque has been at 100 % of the rated torque for one second. Toward the stopper 12.398 mm/s, the slow
  part after it 0.124 mm/s.
- At most 1000 mm/s and 6000 mm/s².
- It counts as arrived within 0.248 mm of its target.
- Programs send it to positions, and may pause a move and go on with it. They must not be able to make it follow a speed or a
  torque.
- Some moves change speed on the way, for the scanner. A program gives the positions and speeds together with the move.
  The rule that does this is called **SledProfile**.
- The laser scanner gets 1024 pulses per revolution from the drive's encoder output.

## The two lights (**Light1** and **Light2**)

- On the first and the second axis of the ECOMODUL. The two are mechanically the same. Programs command them in micrometers,
  as a height above the light's own homing sensor.
- One turn of the motor is 1 mm. The drive is to be set to 8000 increments per turn. It counts down when the light goes up.
- The homing sensor is near the bottom, a normally open switch: Light1's on input 1 of the drive, Light2's on input 2. The
  light drives down until it switches; the switch itself is the reference, position 0. Toward it 5 mm/s, the slow part 0.1 mm/s, both with
  50 mm/s².
- From the sensor up to 78 mm above it may be used.
- At most 5 mm/s and 5 mm/s² outside homing.
- A worm screw holds the light in place without power, so it need not find its reference again after it was
  switched off. There is no encoder: switched off while it moves, nobody knows where it ends, so that must not be possible.
- Programs only send them to positions.
- Programs mostly move the two together, level, as if they were one axis: **LightLift** (heading "Light lift"). Light2's sensor is
  mounted 2 mm lower than Light1's; the lift's height is Light1's. Each light can still be moved alone.

## Rules every program is held to

1. **Interlock1**: the valves FlipperUp and FlipperDown are never on together.
2. **Interlock2**: nor FlipperVacuum and FlipperRelease.
3. **Interlock3**: nor RobotVacuum and RobotRelease.
4. **SledVacuumInterlock**: nor SledVacuum and SledRelease.
   In all four the second one is refused until the first is off.
5. **SledFlipperProtection**: lowered, the flipper comes down on the edge of the sled's carriage when the sled is between 506 and
   1204 mm. It must not be lowered then. The sled moves only while the flipper is confirmed up. Beyond 1204 mm the
   flipper lies on the middle of the carriage and may be lowered.
   A person must be able to switch this protection off by hand when it gets in the way, for a repair for one, and a display
   has to show that it is off. Nothing switches it on again by itself.
6. **Supervision**: at least one program has to show regularly that it is alive. When none has for 200 ms, the machine goes
   to a quiet state and refuses commands to what is in it until a program is there again: the suction valves keep holding
   their plate; the sled and the lights stop; the flipper's valves, all releases, the laser and the three bits to the
   safety controller go off. Lamps and light bars stay as they are and can still be commanded.

## The drawing

Operators and mechanics look at the machine on the debug panel, which shows it on a drawing of its own. The view is from the side:
the sled's travel is a horizontal line with the start at the right; the flipper stands at the left end and comes down to the left;
the two lights move up and down together above the start of the travel, and the barcode laser is beside the flipper. Below
that the operator panel, the robot gripper, the pallet places A to D, the distance sensors and the safety functions. Every
signal and axis a person wants to see or switch is on it, and the sled and the lights are drawn where they are.
