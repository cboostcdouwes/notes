# Round 1, generator B: trip and fault recorders from other fields

## Reformulations

**In the lens's own terms**
- Power-grid protection: a **disturbance or fault record**. A triggered transient capture with pre-trigger and post-trigger data, stored as COMTRADE: a CFG file names the channels, a DAT file holds the samples. The same field keeps a **sequence-of-events (SOE)** list and marks the **first-out** alarm (ISA-18.1).
- Automotive: a **freeze frame** (OBD-II Mode $02). A snapshot of the PIDs taken when a diagnostic trouble code (DTC) is set. It stays until the codes are cleared, and a higher-priority code can overwrite it.
- Accelerators (machine protection): a **post-mortem buffer**. A circular buffer is frozen when the beam is dumped, then read later by slow EPICS clients.
- Logic analyzers: **trigger capture** with a pre-trigger capture ratio.
- Kernel tracing: a **snapshot trigger**, which swaps the live ring buffer with a snapshot buffer when an event fires. Crash dumps use **pstore/ramoops**.
- Aviation: the **data frame map** (ARINC 717 / 647A FRED). The recorded words have no names; a separate description file gives them meaning.
- Trading and substation reporting: **snapshot + incremental with sequence numbers** (FIX/FAST market data), and IEC 61850 **buffered reports with EntryID resync**.
- Network management: an **event notification that carries the state at the time of the event** (SNMP linkDown varbinds).

**Wider:** give several slow, lossy observers a self-described view of a fast cyclic system that is consistent within one cycle, plus durable evidence of the transitions that matter.

**Narrower:** atomically copy 7×24 bits of block info plus 29 status bits in the one 10 ms cycle where "run enabled" falls, hold the copy until every interested client has read it, and label it with names.

**Inverted:** the block State is already latched by the safety PLC. If the live status bits were latched too, or the observer ran inside the cycle (in the server), no edge record would be needed.

## Worked-out options

B1. Trip record, COMTRADE-style (fault recorder): on the falling edge of "run enabled" the cycle loop copies the whole safety slice (block State/Diag, 29 status bits, cycle counter, timestamp) into a numbered record in a ring of the last N trips; a gRPC call returns the latest or one by number, the log prints it; each record carries a config section (block names, layout); clients poll the latest trip number. Cost: ring + edge detector in the cycle, one or two RPCs, a proto message. Sources: https://en.wikipedia.org/wiki/Comtrade ; https://www.manualslib.com/manual/1306902/Abb-Relion.html?page=589
B2. Freeze frame per fault code (OBD-II Mode $02): each block leaving RUN or setting Diag bit 0 raises a code; the server stores a freeze frame of all blocks plus status bits keyed by the code, kept until a client clears it; the run-enabled edge is one more code. Cost: code table, frame store, list/get/clear RPCs, a rule for who may clear. Sources: https://x-engineer.org/?p=5052 ; https://www.obdautodoctor.com/tutorials/obd-freeze-frame-explained/
B3. Post-mortem circular buffer with pre/post-trigger window (accelerators, logic analyzers): the server keeps the last K cycles of the safety image (K=100 ≈ 1 s, ~1 kB); on the edge it freezes e.g. 50 cycles before and 10 after; clients download the window with the trip cycle marked. Cost: freeze/re-arm state machine, a bulk RPC; optional COMTRADE export. Sources: https://epaper.kek.jp/ica03/PAPERS/MP544.PDF ; https://indico.cern.ch/event/423609/contributions/1891374/attachments/895481/1261575/04_Post_Mortem_during_Beam_Operation.pdf ; https://gitea.unpythonic.net/jepler/sigrok-pico/src/branch/main/AnalyzerDetails.md
B4. Sequence-of-events log with first-out marking (SOE recorders, ISA-18.1): every change of block State/Diag and status bits is stamped with its cycle number into an append-only list, the first block to leave RUN per trip marked first-out; clients read after a cursor and replay up to the edge cycle, or the server attaches the reconstructed state to the edge event. Cost: event ring with cursors, replay helper, first-out logic. Sources: https://predig.com/indicatorpage/isa-alarm-sequencing-nutshell ; https://yokogawa.com/us/solutions/services/systems-integration/integrated-solutions/plant-annunciator-and-soe-recording-system
B5. Snapshot plus sequence-numbered stream with resync (FIX/FAST, IEC 61850 EntryID): cycle counter as sequence number; a bounded buffer of per-cycle changes; a client resumes after N or gets a full snapshot then changes, so a stalled client still receives the edge cycle's values. Cost: buffer sized for the longest stall, resume logic, client snapshot+delta code. Sources: https://help.cqg.com/apihelp/Documents/recovery.htm ; https://help.cqg.com/apihelp/Documents/usingtheincrementalmarketdatafeedtodeterminestate.htm ; https://www.se.com/us/en/faqs/FAQ000244329/
B6. Event message that carries its own evidence (SNMP linkDown, GOOSE): the server pushes a "RunEnabledFell" event on a server stream, carrying every block's State/Diag with names, the 29 status bits and the cycle number as copied in that cycle; the live view is a separate call. Cost: one streamed message type; a client not connected at the edge misses it unless a "last event" getter is added. Sources: https://mibs.observium.org/object/IF-MIB/linkDown ; https://www.manualslib.com/manual/1306902/Abb-Relion.html?page=589
B7. Armed single-shot trigger with double-buffer swap and client re-arm (ftrace snapshot, logic-analyzer single mode): on the edge the server swaps live and snapshot buffers and disarms; the snapshot stays until a client calls Rearm; later trips are only counted. Cost: very small in the server; needs a re-arm policy across three consumers. Sources: https://docs.kernel.org/7.1/_sources/trace/ftrace.rst.txt ; https://man7.org/linux/man-pages/man3/tracefs_snapshot_snap.3.html
B8. Separate self-describing recording configuration with a config-change counter (ARINC 647A FRED, COMTRADE CFG, C37.118 CFG-2): block names and layout live in a configuration document outside the code (exported from the TwinSAFE project or a server config file), each entry naming a block and its (index, subindex, bit offset); the server checks it against the read PDO mapping at start-up, serves it as a config frame and stamps data with a config version. Cost: file format plus checker; a rule for mismatches. Sources: https://bac-lac.wayback.archive-it.org/web/20061209233331/http:/www.tc.gc.ca/tdc/publication/pdf/13100/13140ev1_1.pdf ; https://rosap.ntl.bts.gov/view/dot/4404/dot_4404_DS1.pdf ; https://www.manualslib.com/manual/1217070/Ge-T60.html?page=272

## Other titles (not worked out)
- Persistent trip record that survives a server restart (pstore/ramoops)
- Per-value quality/validity flag (IEC 61850 quality bits) instead of forcing State 0
- Latching alarm with acknowledge (IEC 60601-1-8 clause 6.10)
- Inverted: latch the 29 status bits server-side until reset, so current state equals the trip-cycle state
- First-out only: report just which block tripped first and the cycle number
- Cycle-counter stamp on every value read, so clients line up independent reads (consistent cut)
- Trip written as a COMTRADE file on disk, served by file transfer
- Clients tail the server's structured log, which carries the trip record
- System-wide post-mortem event freezing every subsystem's buffers (NSLS-II beam-trip event)
- Full-rate per-cycle stream; the client detects the edge itself
- Distributed-trace span per trip, block states as attributes
- Names read from the device itself (TwinSAFE project upload or CoE description objects)
- Diff-against-baseline record: only blocks not in RUN plus status bits
- Count-and-last-value per block (DTC occurrence counters)
- Operator-screen annunciator pattern (ISA F3 first-out flashing) in the application UI

## Search caveats
- No primary source for the C37.118 config-change bit or COMTRADE's exact channel fields; B8 rests on vendor manuals and FRCS/FRED descriptions.
- ftrace snapshot trigger syntax from general knowledge, not a page read.
