# Notes: other drives vs. interface

## Interface facts (read in code)
- Startup trait: identity, sdo_read, sdo_write, register_write (1/2/4 bytes), image_sizes. Three moments: PreOp, BeforeSafeOp, Op. No register_read, no SDO complete access, no SoE/FoE/EoE, no DC config.
- Bus (ethercrab_bus.rs): into_pre_op_pdi -> into_safe_op -> tx_rx + into_op. No configure_dc_sync, no set_dc_sync, exchange uses tx_rx (not tx_rx_dc). EtherCrab 0.7.1 itself HAS configure_dc_sync / DcSync::Sync0/Sync01 / tx_rx_dc. EtherCrab has no SoE/FoE/EoE API (MailboxType enum only). Non-CoE devices: PDOs configured from EEPROM categories.
- BusMailbox at runtime: sdo_read only (no sdo_write while cycle runs); device.apply has no bus access at all -> all runtime values must go via PDO.
- MAX_SDO_LEN 64, PDI_LEN 128 bytes whole ring, MAX_SUBDEVICES 16.
- AxisCommand: Enable, Disable, Home, MoveTo{pos, speed?, accel?}, MoveBy, Speed, Torque, MoveProfile{..changes}, Stop, Hold, Resume, ResetFault.
- AxisReading: state(Disabled/NotHomed/Idle/Homing/Moving/Error), position i32, speed i32, target, torque Option (0.1% rated), held, fault_code Option<u32>, safe_torque_off Option<bool>.
- Quantity: Value, Position, Speed, Acceleration, Torque. Limits min/max i64.
- iX7NH: PP(1), HM(6), CSV(9), CST(10); RxPDO has 6040,607A,6081,6083,6084,6060,60FF,6071; decel=accel; forces 1C32/1C33:01=0 free run; Enable/Disable unsupported (auto-enables); homing method/speeds by SDO at startup (config struct).
- ECOMODUL: PP + HM only, multi-axis 0x800 offset, PDO 0x1600+0x10*n; speed/accel fixed by SDO at startup (MoveTo ignores speed/accel); Hold/Resume/MoveProfile/Speed/Torque unsupported. Stop via Quick Stop option 5.

## Beckhoff EL70x1 / EPP7041 positioning interface (read in infosys.beckhoff.com/content/1033/epp7041-x002/9269321739.html and 9689803659.html)
- Predefined PDO assignments: Position control, Positioning interface (+Auto start, compact, info data), Velocity control (compact = factory setting).
- Positioning interface: Execute, Target position, Velocity, Start type, Acceleration, Deceleration, Emergency stop. Status: Busy, In-Target, Warning, Error, Calibrated, Accelerate, Decelerate.
- Start types: ABSOLUTE 1, RELATIVE 2, ENDLESS_PLUS 3, ENDLESS_MINUS 4, ADDITIVE 6, *_CHANGE 0x100x, MODULO_SHORT/PLUS/MINUS/CURRENT, CALI_PLC_CAM 0x6000, CALI_HW_SYNC 0x6100, SET_CALIBRATION 0x6E00, CLEAR 0x6F00.
- Velocity scaled to "Speed range" 0x8012:05 (10000 = 100%); accel/decel are ramp TIMES in ms for 0..100%.
- Calibration: cam via PLC (digital input bit in control), velocities 0x8020:09/0A, dir 0x8021:13/14 (SDO).

## EL70x1 PDO assignment (read in infosys.beckhoff.com/content/1033/el70x1/2327891467.html)
- RxPDO 0x1602 STM Control: 0x7010:01 Enable, :02 Reset, :03 Reduce torque. 0x1603 STM Position 0x7010:11, 0x1604 STM Velocity 0x7010:21 (default), 0x1606 POS Control: 0x7020:01 Execute, :02 Emergency stop, :11 Target position, :21 Velocity, :22 Start type, :23 Acceleration, :24 Deceleration. Default SM2: 0x1600,0x1602,0x1604.
- TxPDO 0x1A03 STM Status: Ready to enable, Ready, Warning, Error, Moving positive/negative, Torque reduced, Digital input 1/2, Sync error. 0x1A06 POS Status: Busy, In-Target, Warning, Error, Calibrated, Accelerate, Decelerate, 0x6020:11 Actual position, :21 Actual velocity, :22 Actual drive time. Default SM3: 0x1A00, 0x1A03.
- No torque actual, no fault code in PDO (diag via CoE 0xA010 bits) -> fault_code None.

## AX5000 (SoE)
- S-0-0134 master control word bits: 8,9,11 op mode select; 10 IPOSYNC toggles; 13 halt; 14 enable; 15 drive on. (read infosys ax5000_idn_description/994816011.html)
- Modes S-0-0032: torque 1, velocity 2, position 3/4/0x0B/0x0C. No drive-internal positioning described; "TwinCAT PTP/NCI or CNC is used" as set value generator. (read infosys ax5000_usermanual/13129568267.html)
- Sync: Sync0 only 62.5/125/250 us; Sync1 = NC cycle, must equal S-0-0001/0002 else F412; Sync0 not activated -> F410, Sync1 not activated -> F413; jitter tolerance "ZERO"; F415 if SM2 not written twice. (read infosys ax5000_usermanual/13129566731.html)
- Service channel mapped to EtherCAT mailbox; mapping via S-0-0015/0016/0024; PreOp=phase 2, SafeOp~phase 3, Op=phase 4. (read infosys ax5000_usermanual/13129630859.html)

## EL72x1-0001 DS402 (read infosys el72x1/1976658571.html)
- 0x6060 allowed: 8 CSP, 9 CSV, 10 CST, 11 CSTCA only. No PP, no HM. 0x6502 present. 0x6072 max torque, 0x60C2 interpolation period RO, 0x605E fault reaction.

## IEC 61800-7-201:2015 preview (read assets.vde-verlag.de preview pdf: TOC + scope)
- -201 = profile type 1 (CiA 402). -301 maps type 1 to CANopen, EPA, EtherCAT (and CC-Link IE, POWERLINK in ed2). -204/-304 = type 4 SERCOS, mapped to SERCOS I+II, III, EtherCAT.
- TOC: error codes; FSA (8.2); modes of operation (8.3); 6040/6041/603F/6007/605A..605E/6060/6061/6502; factor group 608F,6090,6091,6092,6096,6097,60A2,607E, SI unit 60A8..60AB; pp (607A,607B,607D,607F,6080,6081,6082,6083,6084,6085,6086,60A3,60A4,60C5,60C6); hm methods 1-37, 607C,6098,60E3,6099,609A; touch probe 60B8..60D8; position control function; ip; pv; tq; vl; csp; csv; cst; cstca; additional sensor interfaces 60E4..; digital inputs 60FD / outputs 60FE; 67FE version.

## ETG.6010
- ethercat.org download page 403 for fetch; Scribd copy blocked by auto-mode classifier (marked ETG internal). NOT read first-hand.

## maxon EPOS4 (read in EPOS4 Communication Guide rel13604 2026-04 via maxongroup.com; EPOS4 Firmware Specification rel9415 2020-04 via cetoni.com mirror)
- Comm guide table 4-15: "Process data: Variable PDO mapping"; "Mailbox (CoE): SDO Request, SDO Response, SDO Complete Access"; "Synchronization: SM-synchron, DC-synchron"; FoE only in Bootstrap (firmware download).
- FW spec 0x1C32:01 sync type RO: 0x0001 Synchronous with SM2 event, 0x0002 DC Sync0. 0x1C32:04 types supported default 0x0406 -> bit0 FreeRun supported = 0 (NOT supported), bit1 Synchronous, bit2 DC Sync0. So no free-run, but SM-synchronous needs no DC from the master.
- 0x6502 default 0x000003A5: PPM, PVM, HMM, CSP, CSV, CST. No profile torque, no IP.
- 0x60C2 interpolation time period: >0 enables demand interpolation in CSP/CSV; 0 = takes setpoint immediately in next 0.4 ms control cycle -> "interrupted and noisy motion".
- 0x6081/6083/6084/6098/609A/607A/6071/60FF RxPDO-mappable; 0x603F, 0x60FD TxPDO-mappable.
- Objects present: 605A,605B,605C,605E (no 605D halt option code listed), 607B position range limit, 607D sw limit, 607F, 6080, 6085, 6086, 60A8-60AA SI units, 60B0-60B2 offsets, 60B8-60BB/60D0/60D5/60D6 touch probe, 60E4/60E5 additional position/velocity, 60FD/60FE digital in/out, 3158 holding brake. No 6072 / 60E0/60E1 torque limit objects.
- Units user-defined via SI unit objects 60A8/60A9/60AA (inc, rev, steps; velocity default rpm-type) -> driver must convert speed (precedent: ECOMODUL velocity_value()).
- Homing methods 1,2,7,11,17,18,23,27,33,34,37, -1..-4 (current threshold, 0x30B2).

## Panasonic MINAS A7B EtherCAT Communication Specification SX-DSV03755 rev 3.0 (read; industry.panasonic.eu PDF)
- Sync modes DC, SM2, FreeRun. "Supported Mode Table": FreeRun: pp yes, hm yes, pv yes, tq yes; csp NO, csv NO, cst NO. SM2 and DC: all seven from 0.25 ms cycle.
- 0x6502: pp, pv, tq, hm, csp, csv, cst (no vl, ip).
- PDO mapping variable, 0x1600-0x1603 / 0x1A00-0x1A03, 32 bytes max each.
- 0x603F TxPDO; 0x6072 Max torque RxPDO (0.1%); 0x60B8 touch probe mappable; 0x607B/0x607D; 0x6086 motion profile type; 0x6091/6092 gear/feed (command units). EoE supported; mailbox types FoE/SoE "not supported".

## EL70x1 manual v5.1 PDF (read; download.beckhoff.com el70x1_en.pdf)
- 0x1C32:01 default 1 (SM2 sync); 0x1C32:04 = 0xC007: free run, SM2, DC supported. "Sync error bit is only required for DC mode".
- 0x8012:05 Speed range; velocity normalised to it; accel params in ms. 0x8012:32/36 input function: normal / hardware enable / PLC cam.
- Start types table 6.6.6 confirmed incl. ENDLESS_PLUS/MINUS "direct specification of a speed", *_CHANGE "dynamic change of the target position during a travel command".

## EL72x1 manual PDF (read; download.beckhoff.com el72x1_en.pdf)
- "The EL72x1 must be operated with a real-time capable computer and distributed clocks." Cycle times multiple of 125 us.
- Homing: "Referencing is not available via the online commissioning tab..., since the reference cam cannot be directly connected to the EL72x1" -> homing done by the NC (MC_Home, bCalibrationCam).
- Torque limitation MDP742 0x7010:0B / DS402 0x6072.

## ETG.6010 secondary sources (document itself NOT read)
- Beckhoff Application Note ET9300 v1.10 (read; download.beckhoff.com an_et9300_v1i10.pdf) ch.10: SSC CiA402 sample "as described in [1]" = ETG.6010; "supports cyclic synchronous position (csp) and cyclic synchronous velocity (csv)"; "All mandatory and some optional object are defined": 603F,6040,6041,605A,605B,605C,605E,6060,6061,6064,606C,6077,607A,607D,6085,60C2,60FF,6502; PDOs 0x1600 (csp+csv), 0x1601 (csp), 0x1602 (csv), 0x1A00-0x1A02; "objects from 0x6000 to 0x67FF are incremented with 0x800 for each axis"; max two axes in sample.
- Renesas R01AN3854EJ0110 EC-1 CiA402 manual (read; cites ETG6010 V1.0.0): supported modes csp+csv only (pp, hm, pv, tq "Not supported"). Categories: 6040 M, 6041 M, 6502 M, 60C2 M, 6064 M(csp), 607A M(csp), 606C M(csv), 60FF M(csv), 6077 Conditional, 603F O, 605A/B/C/E O, 6060/6061 O, 607B/607D O, 6085 O, 6065/6066/60B1/60B2/60F4 O.

## Code facts checked late
- BusMailbox (runtime) serves only port client SDO reads (cycle.rs MailboxServer); Device has no runtime mailbox hook.
- convert.rs Linear scales position, speed, acceleration with the same ratio; torque passes through.
- ethercrab_bus.rs never calls configure_dc_sync / set_dc_sync / tx_rx_dc.

Since 2026-12-18 the lines on the iX7NH and the ECOMODUL above no longer describe the draft's drivers: see
*Axis commands on both drives* in `server-architecture.unsettled.md`.
