**Reformulations**
- Spacecraft: safe mode entered by fault protection; exit is up to the ground.
- Rail: restoring a section after the system lost track of it; assume "occupied" until proven otherwise.
- Distributed systems: a holder whose lease ran out, unknown to itself, must not have effect.
- Nuclear: a sealed-in protective action; resetting it must not move equipment.
- Wider: every command rests on assumptions about the machine; an interruption voids them.
- Narrower: after any gap longer than the output watchdog, the server's output image no longer describes the hardware and must not be resent.
- Inverted: if nothing were persistent (each output and motion needed continuous renewal by its commander), no fallback would be needed. A held vacuum then needs a standing renewal.

**Worked-out options**

G1. Safe mode as a running builder function, not a table of values: any monitor (ring, device, stall, commander code) requests one mode.
- On entry, pending commands and motion sequences are discarded, and a builder function runs each cycle. It can hold vacuum or close valves as far as devices answer.
- Exit is an explicit command, after which nothing is replayed.
- Source: https://en.wikipedia.org/wiki/Safe_mode_in_spacecraft
- Cost: one mode flag, a queue flush and a hook. The hook is builder code that must cope with missing devices, and it is harder to review than values.

G2. Control epoch (fencing): the server keeps a number that rises on every lasting loss.
- Every command, running move and held output is stamped with the epoch it was accepted in. The output stage ignores anything with an old stamp, so "nothing returns by itself" follows from one check.
- A stall is caught as a lease: if the time since the last completed exchange exceeds the device watchdog time, the epoch rises even though the ring looks healthy.
- Clients may send the epoch they last saw and are refused if it is stale, which also tells them what happened.
- Source: https://martin.kleppmann.com/2016/02/08/how-to-do-distributed-locking.html (search summary only)
- Cost: small in the core. It touches every place that stores intent, and checking the epoch on client commands changes the protocol.

G3. Per-resource "unproven" state, restored one at a time (axle counter reset): there is no global fallback to leave.
- A loss marks each affected output and axis unproven. It sits at its stated fallback until a fresh command for that item.
- Some items need proof first, for example an axis position confirmed or homed. This corresponds to the conditional reset (allowed only if the last record looks consistent) versus the preparatory reset (stays restrictive until one proving movement).
- Partial loss comes free: only the resources on the lost device are marked.
- Source: https://en.wikipedia.org/wiki/Axle_counter
- Cost: state per resource, and dependencies between resources (an axis that needs a flipper output) are not covered. Clients see mixed states.

G4. Per-channel substitute value, pushed to the device where the hardware allows: each output declares off, on or keep on loss.
- At load the server configures the device's own error behaviour to match, or rejects a configuration the device cannot honour.
- The same table is applied by the server for losses it can still act on, so both paths agree (R10).
- Sources: CANopen 6206h/6207h as vendors describe it, https://www.manualsdir.com/manuals/330024/burkert-type-8640.html?page=74 ; watchdog, https://infosys.beckhoff.com/content/1033/el28xx/1036979339.html
- Cost: a capability description per device type. On plain EtherCAT output terminals the only lever confirmed is the SM watchdog time. Setting it to 0 keeps outputs indefinitely, only from revision -0016, and Beckhoff warns of damage. I did not confirm that the EL2008 has a settable substitute value.
- The same page says the terminal stays in OP when the SM watchdog trips, so a state check alone will not show that outputs dropped.

G5. Severity ladder: a few ordered reactions (for example warn, stop motion, fallback, ring off).
- Each cause and each commander requests a level, and the highest active one wins. A level never lowers by itself.
- The builder states per output what each level does. R1 holds if all loss causes are wired to the same level.
- Source: https://docs.px4.io/main/en/config/safety.html (first 100000 characters read; it confirms the severity order, not the latching)
- Cost: simple arbitration of simultaneous causes. Configuration grows as levels times outputs, and unused levels add complexity.

G6. Sealed-in latch with first-out record: any cause sets one latch and records the first cause, the later ones and a time.
- Reset is refused while a cause is still present. Reset only clears the latch; outputs and axes stay as they are until commanded.
- Sources: https://www.nrc.gov/reading-rm/doc-collections/gen-comm/bulletins/1980/bl80006 (search summary only, direct fetch gave 403) ; first-out sequences, https://predig.com/indicatorpage/isa-alarm-sequencing-nutshell (search summary only)
- Cost: very small. It adds one operator or client step (reset) before the new command.

G7. Crash-only: there is no separate in-process recovery path.
- On a lasting loss the server drops the ring (or exits) and comes up again through normal startup. The fallback state is by definition the startup state, and no old intent can survive because none is kept.
- Source: https://www.usenix.org/legacy/events/hotos03/tech/full_papers/candea/candea_html/ (search summary only)
- Cost: little new code. Startup must be safe with a plate held (no output glitch), homing and diagnostics must be persisted or redone, clients are disconnected, and partial loss (R11) is impossible.

G8. Recloser with lockout: communication (never outputs or motion) is re-established automatically a limited number of times.
- After N losses within a window it locks out until a deliberate reset, so a flapping connector cannot cycle the machine endlessly.
- A "work tag" variant lets someone set zero retries while working on the machine.
- Sources: https://www.manualslib.com/manual/1383184/Ge-L60.html?page=558 (search summary only) ; Erlang restart intensity, https://www.erlang.org/docs/20/design_principles/sup_princ.html
- Cost: a counter and a window to tune. It is an add-on to one of the latch options, not a complete answer.

**Other titles**
- Arm, then command: two-step re-arm that expires (DNP3 select-before-operate).
- Re-arm must quote the loss record number, proving the sender has seen it.
- Dead-man outputs: every output expires unless renewed by its commander.
- Lift rescue run: a bounded slow move to a park position after the loss, where devices still answer.
- Supervision tree: the builder groups devices, and a loss takes down its group or everything.
- Trip then post-trip: acknowledge accepted only at standstill (ETCS).
- Lifecycle state machine with an error-processing transition (ROS 2).
- Power-on behaviour attribute per output, including "previous" (Matter; "previous" conflicts with R3).
- Pre-flight checklist: resumption gated on builder predicates, not on a bare reset.
- Grace hold before acting: a second timer between detection and fallback (PX4 action delay).
- Anti-asphyxia principle: choose hardware whose de-energised position is already the wanted state, so software does nothing.
- External hardware hold: latching or bistable valves keep the vacuum without the server.
- Scheduled safe plan: the server preloads what to do, a second small processor executes it when the PC goes quiet.

**Not confirmed**
- IEC 60204-1 clause 7.5 text (only the heading seen), IEEE 603 wording.
- How infusion pumps behave after power returns, and lift correction runs.
- Spacecraft schedule suspension and ground-only exit.
- A generic CiA 401 definition of 6206h/6207h; vendor manuals disagree on the bit meaning.
- Only the two Wikipedia pages, the PX4 page and the Beckhoff watchdog page were actually read. Everything else rests on search summaries.

No files changed. No private names went into searches.
