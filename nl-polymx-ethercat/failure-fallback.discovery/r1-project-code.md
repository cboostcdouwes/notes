Lens H: the field's own practice plus this project's code and design. I changed no files and did not open failure-fallback.md or its folder.

## Facts from the draft code that any option has to handle
Read in the code, not run.

1. **A stall sends the old levels again.** `Cycle::step` (cycle/mod.rs) exchanges first; functions and encode come later. The first exchange after a stall therefore carries the image from before it, and outputs the device watchdog dropped come back on. Any reaction must act on `woke.missed` before `exchange()`.
2. **A function block reacts even later.** `bus.overruns` is written in `publish`, so a block sees it one period late, and two exchanges carry old levels.
3. **Queued commands still run.** Commands queued during a stall are applied in the first period after it, before any cycle function has run.
4. **Blocks and sequences carry on.** One that sets outputs from inputs, or waits mid-sequence, goes on when control returns. That breaks R3 unless it can see the loss.
5. **A cable or ring failure is easier.** Functions and encode run while exchanges fail, so a fallback written then is what the first good exchange carries. Devices before a break still get frames.
6. **A dead process ends differently.** It ends in the devices' watchdog state and then start values (off), not the builder's fallback (R1, R6). I saw no setting for output start levels.
7. **Some losses end in a restart anyway.** A device that left OP keeps the ring "failed" until a restart. The existing `fallback` block only stops axes; it does not disable them.

## Reformulations
- **Spacecraft (FDIR):** "safe mode": enter autonomously, leave only by ground command.
- **Fieldbus I/O:** "substitute or fail-safe values" on the device, and "reintegration" after a fault. The reintegration term is from my own knowledge (PROFIsafe), not from a page I read.
- **Distributed systems:** "lease expiry and fencing": authority to drive an output expires, and stale orders are refused.
- **Wider:** which commanded state outlives an interruption of its commander.
- **Narrower:** which bytes the first good exchange after an interruption carries.
- **Inverted:** if off and unpowered were always acceptable, no software fallback would be needed, only watchdogs, spring or bistable actuators, and a restart.

## Worked-out options

H1. Give the existing fallback block more triggers
- What: the `fallback` block (functions/utility.rs) takes a list of causes beside the heartbeat: `bus.exchange_failed` true for a time, missed periods, and a virtual `<name>.trip` that a heartbeat block or other code writes (R9). The fallback table, the guard and the stop of axes are reused.
- Needs: `woke.missed` handled before the exchange (facts 1 to 3), for example as a level the cycle sets at the start of the period plus one extra function pass or encode before `exchange`. Count the failed time by clock, not periods: with no link each exchange waits about 30 ms.
- R3 holds for ring loss. Blocks added after it can override it.
- Cost: smallest; one block and a small cycle change. Zones (R11) come free as several blocks.
- Source: project code.

H2. A built-in "control lost" step in the cycle, with fallbacks stated on signals
- What: each output and axis states its fallback in its `[signal]` table. The cycle owns one state with a reason (`bus.lost`, readable, client-writable to trip). It runs before the exchange and again after the functions, so it always has the last word, and it rejects device commands queued before or during the loss.
- Fieldbus I/O has the same choices per channel: off, hold, substitute value.
- Cost: a new part in the core plus loader keys. It overlaps the heartbeat block's table, although the user keeps the quiet client separate.
- Sources: https://infosys.beckhoff.com/content/1033/ep4378/8662068363.html, https://www.manualslib.com/manual/3267074/Abb-Ac500-Plc.html?page=1029

H3. Push the fallback into the devices
- What: the machine file states per device the watchdog time and, where the device has it, the reaction. The driver writes these at start (`Startup::register_write` and `sdo_write` already exist). Examples: ESC process-data watchdog 0x0420 (default 100 ms, 0 disables); EL2xxx/EP analog outputs 0x80n0:05 (default value, ramp, or last value) with 0x80n0:13; CiA 402 drives 0x6007, 0x605A and 0x605E. The server's own reaction is then only "write the same values and do not resume".
- Gives: the only option here, besides hardware, that also covers a dead PC or pulled cable (R10).
- Limits: a plain digital terminal such as EL2008 offers, as far as I know, only drop or keep (watchdog off); unconfirmed. Keeping is hazardous for any output that must go off. Drive support and value meanings differ by vendor.
- Cost: keys per driver, readback checks, a bench test per model. A start check that the server trips no later than the devices do.
- Sources: https://download.beckhoff.com/download/document/io/ethercat-development-products/ethercat_esc_datasheet_sec2_registers_v3.3.pdf (search summary only), https://webhelp.kollmorgen.com/studio/Content/Kollmorgen%20Studio/Object%20Dictionary/Abort_connection_option_.htm (search summary only)

H4. Treat any lasting loss as the end of the process
- What: on a trip the cycle aborts before sending anything more. Watchdogs drop the outputs, the supervisor restarts the server, and it starts with everything off and axes disabled. Add `Restart=` and systemd `WatchdogSec`, fed from the cycle's progress, for a hung process.
- Gives: R1, R3 and facts 3 and 4 by construction, and the same path as a crash (R12).
- Gives up: R6 (the state is "off"), R5 beyond a log line, R9 unless a trip is also an exit, R11.
- Needs: the ring must be able to come up again. A start with the ring still broken stays in PRE-OP and keeps serving or exits, as `main` chooses. Unconfirmed: how a drive behaves through this.
- Cost: very small in code; supervisor configuration in the release.
- Source: https://man7.org/linux/man-pages/man3/sd_watchdog_enabled.3.html

H5. Commands and outputs carry a lease (fencing)
- What: the cycle keeps a control epoch. Every commanded value is stamped with the epoch it was given in; a loss raises the epoch. Encode sends a commanded value only if its epoch is current, otherwise the signal's fallback. Commands submitted under an old epoch are rejected. Function blocks' `set`s are stamped too, so they must see the new epoch and set again.
- Gives: R3 structurally, without writing every output every period, and covers facts 1 and 3 if the epoch rises before the exchange.
- Cost: a stamp per target, epoch in the port's commands or a flush of the queue, drivers or `Core` must handle "stale" for axes. Blocks that set only on change need reworking (fact 4 is not solved, only exposed).
- Source: the general fencing-token pattern, from my own knowledge; no page read.

H6. A machine-wide state (safe mode, or PackML's Aborted) that machine code takes part in
- What: a `running / lost` state with the cause. The core only detects, latches and tells. `config.on_loss(|io| ...)` lets the builder's code set the state and reset its sequences; sequences are dropped and restarted from the top. Leaving needs no acknowledge that moves anything: the next command after control is back is enough (R3).
- Gives: handles fact 4, which per-output tables do not. Fits other machines, since "hold vacuum, close valve" is code.
- Cost: a hook plus restartable sequences (today `sequence` takes a `FnOnce`, so this changes). More to review than a table.
- Sources: https://www.plcopen.org/sites/default/files/downloads/mapping_of_omac_state_diagram_v8.pdf, https://swehb.nasa.gov/x/eQMfBg

H7. Make the fallback a property of the wiring and actuators, outside the server
- What: the server toggles a "control alive" output only while it has control. An external watchdog relay removes the supply of the output group that must drop. Actuators that must keep their state (plate vacuum) use bistable or spring-return valves on a supply that stays. A latching relay with a re-arm output means nothing is repowered until commanded.
- Gives: identical behaviour for cable, PC, process and stall, independent of software timing.
- Cost: hardware per machine; no help for axis motion unless wired to the drive's inputs; R6 lives in the schematic.
- Source: LiteX-CNC's watchdog latch is a related pattern: https://litex-cnc.readthedocs.io/en/stable/modules/watchdog.html

H8. Ride through on the device side and decide on return
- What: invert the trigger. The server does not guess a threshold in periods; after any gap it asks the devices whether their watchdog expired (ESC watchdog status and counter registers 0x0440 and 0x0442, from my own knowledge, not confirmed) before it sends outputs. Expired means lost and apply the fallback; not expired means nothing changes.
- Gives: R7 and R10 agree by construction, and the open question "how many missed periods" goes away for watchdog devices. It also catches the case the bench found, where the device stays in OP.
- Cost: a register read in the process image (mapped by FMMU) or a mailbox read before resuming; bus-layer work, possibly not supported by EtherCrab. No help for non-watchdog outputs.
- Source: https://download.beckhoff.com/download/document/io/ethercat-development-products/ethercat_esc_datasheet_sec2_registers_v3.3.pdf (I did not read the register pages)

## Other titles
- One fixed fallback, all off and axes disabled, no configuration
- Hold everything: disable device watchdogs
- Outputs that need refreshing: every "on" has a time to live that clients renew
- A second EtherCAT master on standby takes over
- Ring redundancy so a cable break is no loss
- A small separate guard process that owns the ring and applies fallbacks when the server stalls
- Controlled ramp-down sequence per axis before disable
- Loss zones per device, with a working counter per zone (R11)
- Re-arm by a physical button
- Record the output image at the loss and offer a client "restore"
- Fallback chosen by cause (rejected by R1, listed for completeness)

## Sources and limits
I read one page in full: the Beckhoff EP4378 watchdog page. All other web claims come from search summaries. Also seen: https://linuxcnc.org/docs/devel/html/en/man/man9/estop_latch.9.html, https://control.ros.org/master/doc/ros2_control/hardware_interface/doc/hardware_components_userdoc.html

Not confirmed: the IEC 60204-1 restart wording, EL2008-specific watchdog options, how PolyMX's two drives react to watchdog expiry or comm loss, and anything on Modbus fault actions.

Project files referred to are under /home/cboost/Cboost/Notes/nl-polymx-ethercat/split-architecture.draft/crates/.
