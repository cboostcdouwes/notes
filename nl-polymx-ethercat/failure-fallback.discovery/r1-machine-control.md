**F report: how industrial and motion control handle loss of control**

**The problem in this field's names**
- Fieldbus I/O and DCS: "fault action / fault value", "substitute values", "output behaviour in stop".
- Drives (CiA 402): "abort connection" reaction and "fault reaction".
- Motion (PLCopen): the axis goes to "ErrorStop", leaves it only by reset, and running commands are aborted.
- Safety fieldbus: "passivation" and "reintegration". Packaging (PackML): "abort, clear, reset".
- Wider: what is the machine's state whenever nobody is validly commanding it, including at startup and shutdown?
- Narrower: what does each output do when its command stops being valid, and what makes it valid again?
- Inverted: can loss be made harmless in hardware, so that the software needs no special reaction?

**What the documents recommend as the standard route**
- I found no ETG normative recommendation on how a master should react to loss. The common route in vendor documents has these parts:
  - The device's SM watchdog (default 100 ms) sets its outputs to a safe or configured state.
  - The master checks working counter or WcState every cycle and switches its outputs to a safe state itself.
  - A slave that fell to SAFE-OP is brought back to OP by the application, with valid output data sent first.
- Drives: the reaction to communication loss is set per drive (0x6007, pointing on to the fault reaction 605Eh or quick stop 605Ah). Value sets and defaults differ between vendors.
- Motion: ErrorStop accepts no motion block until a reset.

**Options**

F1. Declared fallback value per output and axis: the server applies it.
- What: each channel is configured as off, hold or a value, and each axis as quick stop, ramp or disable. Any cause switches the whole table on.
- Sources: https://help.plc.abb.com/AB270/_cds_edt_device_plc_settings.html (retain / default / execute program), https://www.rockwellautomation.com/en-be/docs/studio-5000-logix-designer/38-00/contents-ditamap/mod_props_dia_bx_flt_idle_act_tab.html (reset / hold / safe state). WAGO couplers have per-channel substitute values (search snippet only).
- Cost: config schema, a fallback latch and one branch in the output path. It cannot act while the server is stalled or the ring is silent.

F2. Reaction resident in the devices: the builder's choice is written into terminals and drives at startup.
- What: per-channel "Safe State Active / Value" on some Beckhoff digital outputs, SM watchdog time, and 0x6007 / 605E / 605A on drives. With Active false, the output holds its state.
- Sources: https://infosys.beckhoff.com/content/1033/el28xx/1535458699.html, https://infosys.beckhoff.com/content/1033/el10xx_el11xx/1036979339.html, https://en.nanotec.com/products/manual/n5-canopen-en/object_dictionary%2Fod_motion_0x6007.html (from search summary).
- Cost: support differs per device, so config needs per-device-type knowledge and must reject a choice a device cannot do. SM watchdog = 0 gives "hold" but removes the protection (only from terminal revision -0016). I did not confirm that the EL2008 has any safe-state object.

F3. One machine-wide state with abort, clear and reset (PackML / PLCopen ErrorStop).
- What: every cause enters "aborting" (stop axes, set outputs), then "aborted" (commands refused), then an explicit clear/reset leads back to idle. Outputs stay in fallback until commanded. A client or a server function can issue the same abort (fits R9).
- Sources: https://reference.opcfoundation.org/specs/OPC-30050/6.3.8, https://infosys.beckhoff.com/content/1033/tcplclib_tc2_mc2/70041995.html (PLCopen diagram, search result).
- Cost: a state machine visible in the client API and a reason code. Every command handler has to respect the state. PackML's 17 states are far more than needed, so this would be a subset.

F4. Passivation and reintegration per group.
- What: loss passivates only the affected group (substitute values). The group reintegrates after the link is healthy again and someone acknowledges. Groups can follow devices, as TwinCAT SyncUnits group working counters.
- Sources: https://download.sew-eurodrive.com/download/html/31985165/en-EN/4222200500355538300043.html (acknowledge only once the exchange is fault-free), https://infosys.beckhoff.com/content/1033/ethercatsystem/2474149131.html.
- Cost: a group map in config, validity per group, and a rule for functions that span groups. This is the R11 option; with one group it collapses to F3.
- Note: your R3 is stricter than a plain acknowledge. Reintegration must not restore old command values.

F5. Commands expire: no latched machine state, only invalidated commands.
- What: a loss aborts every running motion and discards every stored output command. Each output shows its fallback until a new command for it arrives. No reset step.
- Sources: PLCopen "CommandAborted"; ros2_control stops the controllers that use a failed hardware component: https://control.ros.org/rolling/doc/ros2_control/controller_manager/doc/userdoc.html
- Cost: small. A client that keeps sending resumes at once unless commands carry an epoch or session number. Functions with internal state need a reset hook.

F6. One freshness deadline as the only detector, with a ride-through stage.
- What: all causes are measured as "time since the last good exchange" per device, including the server's own late cycle. Under the limit nothing happens; over it, the one reaction starts. Sinamics likewise waits an additional monitoring time before OFF3.
- Sources: https://manualshive.com/en/manual/siemens/sinamics/376255?page=124 (search summary), https://infosys.beckhoff.com/content/1033/el10xx_el11xx/1036979339.html, CODESYS task watchdog including "omitted cycle": https://help.plc.abb.com/AB270_en/_cds_obj_task_configuration.html
- Cost: small. After a stall, the check has to run before the first frame is sent, or the old output image goes out again. The device watchdog time and the server limit must be chosen together.

F7. Fallback as builder code or a fallback controller.
- What: instead of a value table, a function runs in the cycle while the fallback is active, for example to keep vacuum or sequence a stop.
- Sources: CODESYS "Execute program" at stop (ABB page in F1); ros2_control `fallback_controllers` (used there for controller errors, not for hardware errors).
- Cost: flexible but harder to predict and review (R12). It runs only when the server runs and can reach the device.

F8. Make the process hold itself and let everything else drop to zero.
- What: bistable or detented valves, check valves on vacuum and holding brakes keep the load with no output energised. The software reaction is then always "all off, axes stopped".
- Sources: https://control.com/news/new-compact-valve-from-schmalz-centralizes-vacuum-gripping/ (bistable valve keeps state on power interruption, search summary), https://image-ppubs.uspto.gov/dirsearch-public/print/downloadPdf/12134528 (search result).
- Cost: hardware changes on the machine; little software. It does not serve builders who cannot change the pneumatics.

**Other titles**
- External watchdog relay fed by a toggling output, cutting actuator power when the toggle stops.
- Hand the reaction to the safety controller (safe stop input or STO), with the server only reporting.
- Two independent latches, one for I/O and one for motion.
- Fail-closed startup path: a loss re-runs the same sequence as server start.
- Restart the server process on any loss.
- Cable redundancy so a single break is not a loss: https://www.acontis.com/en/fpcr.html
- Hot-standby master.
- Automatic return with no acknowledge for losses shorter than a second limit.
- First-out latched cause register, and publishing a "connection broken" state as VDA 5050 does.
- "Keep running degraded": inputs hold last value, warning only.

**Limits for any option (my inference, not from one source)**
- A terminal that switched itself off will switch on again as soon as process data resumes if the master's output image still has the bit set. R3 therefore needs the image cleared or replaced before exchange resumes.
- While the ring is silent or the server stalled, only device settings and hardware act.

**Not confirmed**
- IEC 60204-1 and ISO 14118 wording on restart after restoration: only tables of contents seen (ISO 14118 has a clause on unexpected start-up upon restoration of power).
- ETG.1000 / ETG.1020 text; CiA 401 output error-mode objects (0x6206/0x6207); the IgH watchdog function details; SOEM and Franka recovery behaviour.
- One Beckhoff page says SM watchdog expiry leaves the slave in OP, while other sources report a drop to SAFE-OP with AL status 0x001B. This likely depends on the device; test on the bench.

**Pages read in full (fetched)**
- https://infosys.beckhoff.com/content/1033/el10xx_el11xx/1036979339.html
- https://infosys.beckhoff.com/content/1033/el28xx/1535458699.html
- https://control.ros.org/rolling/doc/ros2_control/hardware_interface/doc/handling_errors_during_read_write.html
- https://control.ros.org/rolling/doc/ros2_control/controller_manager/doc/userdoc.html
- https://help.plc.abb.com/AB270/_cds_edt_device_plc_settings.html
- https://docs.etherlab.org/ethercat/1.6/doxygen/group__ApplicationInterface.html (first part only)

Everything else comes from search-result summaries, as marked or implied above. No files were changed.
