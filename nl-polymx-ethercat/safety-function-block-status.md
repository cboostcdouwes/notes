# Safety function-block status for clients

## Problem
Confirmed by the user: 2026-12-03
For each of the EK1960 safety PLC's function blocks, the QC app (stop cause and HMI fault display), the debug panel
and the server's log must be able to see the block's current state and diagnosis, so they can say which device
stopped the cell or faulted. For the cycle in which `saf_run_enabled` falls, a client must be able to see the block
values exactly as they were in that cycle, alongside that cycle's live status bits. Today the server reads these
entries from the bus, but no client can see them.

## Situation
- The EK1960 (TwinSAFE compact controller, ring position 9) runs safety project "rebuild v3" (2026-12-03), not yet
  verified in TwinCAT; names and counts may still change (safety spec artifact, read 2026-12-03).
- The project maps, in TxPDO 0x1BF8, 7 function-block info entries of type `INFODATA_FB_3`: `State` (USINT, bit 0)
  and `Diag` (UINT, bit 8), 24 bits packed, 21 bytes in all. Blocks in execution order: `FB_EStop_S11`, `_S12`,
  `_S15`, `_S16`, `FB_EStop_Robot`, `FB_LightCurtain`, `FB_Door` (door not wired, stays SAFE). CoE indexes and
  subindexes not given; on the 2026-11-17 bench project, block 1 was `0xF188:01` (8 bits) + `0xF18C:01` (16 bits)
  (spec; `server/lib/src/drivers/ek1960.rs` test fixture `bench_tx`).
- States: 0 undefined/no data, 1 RUN, 2 STOP, 3 SAFE, 4 ERROR (needs acknowledge), 5 RESET, 6 START. Diag bit 0 =
  the device's two channels disagree; bits 1–3 further input pairs, 4–5 feedback errors (unused), 8–11 repeat 0–3
  (spec).
- The spec calls the block state the latched view, more reliable than the 29 live bits for short events. The
  stop-cause evaluation on the falling edge of `saf_run_enabled` checks blocks in ERROR first, then SAFE/START per
  device, and must run "in the same cycle as the edge" because live bits are not latched (spec).
- The HMI is to show any block in ERROR or any `_fault` bit, with the device's name and an Acknowledge button
  (spec, *HMI summary*).
- The signals are not safety-rated: display, sequencing and logging only (spec). Matches N1 in
  `generic-api-proposals.md` (no safety-function claim).
- The server already lists every mapped entry at init and reads any input entry by `index:subindex`
  (`Ek1960::input_value`, `server/lib/src/drivers/ek1960.rs`). Nothing exposes it over gRPC.
- The 29 standard input bits and 3 command bits are mapped (`machine.toml`: `inputs = 29`, `outputs = 3`, commit
  `73d3126`), but only bit 0 (`SafetyActive` = `saf_run_enabled`) is a named signal. Adding a name still needs
  server/API support (`docs/guide/machine-toml.md`).
- Existing client planes: `io.proto` (closed enums, being replaced), `signal.proto` (by name, `Describe`, `Watch`
  streams on change), `diagnostics.proto` (per-device bounded reads of raw register sections, read-only),
  `faults.proto` (fault snapshot stream). `API_VERSION` 0.0.5 (repo).
- Clients: the QC app imports the PolyMX client package; the server is a separate process (decision 2026-11-03, M5).
  The debug panel is a client too (`client/debug_panel.py`). Consumers of the block status: the QC app for the
  stop-cause evaluation and for the HMI fault display, the debug panel, and the server's own logging (user,
  2026-12-03).
- Scope: the function blocks' info data only. The 29 status bits and 3 commands are implemented first as ordinary
  I/O and need no decision (user, 2026-12-03).
- Client latency: gRPC plus Python, 12–20 ms reply gaps, 560 ms worst scheduling gap, against a 10 ms cycle
  (decisions.md, 2026-11-03).
- Reads are open to every client regardless of protocol version (decisions.md, 2026-11-03).
- The library is being split into a generic part and a PolyMX part; the EK1960 driver is a device model (generic),
  the block names are this machine's project (decisions.md M1; assumed classification).
- Time horizon: needed for commissioning the rebuilt safety project on the rig; without it the stop cause and the
  faulted device cannot be shown (user, 2026-12-03).

## Requirements
| # | Requirement | Reason (what breaks without it) | Source | Priority | Verified |
|---|---|---|---|---|---|
| R1 | The QC app, the debug panel and the server's log can each see every function block's state and diagnosis | The HMI cannot name the faulted device; stop causes of short events are lost; commissioning has no view of the blocks | user request; user, 2026-12-03 (consumers); spec *HMI summary*, *Finding the cause* | must | yes |
| R2 | A client gets each block's name in the safety project with its values, without a client-side list of blocks | Logs and HMI messages must name the device; an added or renamed block must show up without a client change | user, 2026-12-03 ("names from the server"); spec *HMI summary* | should | yes |
| R4 | For the cycle in which `saf_run_enabled` falls, a client can see the block states and diagnosis exactly as they were in that cycle, alongside that cycle's live status bits | The stop cause must be judged on the edge cycle's values; client latency (12–20 ms, gaps to 560 ms) means a later read may show changed values | user, 2026-12-03 ("exact edge cycle"); spec *Finding the cause* | must | yes |
| R5b | While the block data is absent (EK1960 not exchanging, before init), a client can tell "no data" from a real state and never sees a stale one; the spec's state 0 (undefined) is an accepted encoding | A stale RUN would hide a stop; the spec's state 0 already means "no data", so nothing beyond it is needed | user, 2026-12-03 ("state 0 is enough"), replaces R5; spec *General rules* | should | yes |
| R8 | A client can tell when a stop record it has not read was replaced by a newer one; only the latest record is kept | A stop, restart, stop within one client gap would otherwise hide the first stop | user, 2026-12-03 ("latest only") | should | yes |
| R9 | A stop record survives a server restart | The QC app and the server log already record the cause | user, 2026-12-03 ("in memory is fine"); comes back if a restart before anyone reads the cause becomes a real loss | won't | yes |
| R6 | A change of the safety project (blocks added, removed, renamed or moved) needs no server code change | The project is unverified and will change during commissioning | user, 2026-12-03 ("try to design around no code changes; a should"); spec status | should | yes |

## Options
| # | Summary | Fits | Costs | Reversibility | Verdict |
|---|---|---|---|---|---|
| O1 | User's proposal: a gRPC protocol for the info data | Every delivery option below is gRPC; this row is realised by whichever leads | — | — | covered by the delivery options (C1 leading) |
| B1 | Trip record, COMTRADE-style (fault recorder): on the falling edge of "run enabled" the cycle loop copies the whole safety slice (block State/Diag, 29 status bit | | | | merged into C1: same in-cycle latched trip record; C1 adds the live view |
| B2 | Delivery: freeze frame per fault code (each block leaving RUN raises a code with a frame of all blocks), cleared explicitly | R4 (the edge as one more code) | No live table (R1); who clears with three consumers; medium | costly | trailing (R1) |
| B3 | Post-mortem circular buffer with pre/post-trigger window (accelerators, logic analyzers): the server keeps the last K cycles of the safety image (K=100 ≈ 1 s, ~ | | | | merged into C3: same frozen pre/post window |
| B4 | Delivery: sequence-of-events list with first-out marking; clients replay to the edge cycle | R1, R4 (a complete cycle-stamped list lets a client rebuild the edge cycle exactly, while retained); first-out | Clients reconstruct the edge state by replay, or the server attaches it (= C1); medium | costly | trailing (tie on requirements, broken by cost) |
| B5 | Snapshot plus sequence-numbered stream with resync (FIX/FAST, IEC 61850 EntryID): cycle counter as sequence number; a bounded buffer of per-cycle changes; a cli | | | | merged into A2: same gap-free sequence-numbered stream with resync |
| B6 | Delivery: a pushed 'run enabled fell' event carrying the cycle's block values and bits | R4 for a connected client; smallest change | A client not connected at the edge misses it (R4); with a last-event getter it becomes C1 | costly | trailing (R4) |
| B7 | Delivery: armed single-shot snapshot swap, re-armed by a client | R4 for the first trip | Trips before re-arm are not captured; three consumers contend over re-arm (R1, R4); small | costly | trailing (R4) |
| B8 | Naming variant of C7: the machine file's block table plus a table version served to clients and stamped on every message (COMTRADE CFG / FRED style), so clients that cache names see a change | R2, R6; clients may cache names safely | Small on top of C7; versions the table, not the safety project, so it does not close H10 | cheap | trailing (same cells as C7, tie; adopt with C7 if clients cache names) |
| A1 | Server-side first-out / stop-reason record (PackML Admin.StopReason, first-out annunciator): in the edge cycle the cycle task copies all block State/Diag and th | | | | merged into C1: same in-cycle latched stop record (PackML StopReason); C1 adds the live view |
| A2 | Delivery: buffered, sequence-numbered change stream with resync and integrity snapshots (IEC 61850 BRCB). Joins B5 (FIX/FAST snapshot + incremental): same gap-free stream with resume | R1, R4 (gap-free up to buffer), R5b; every change kept | Per-client bounded queues, resume/overflow logic, client snapshot+delta code; keeps every change, which R3 (dropped) wanted; medium | costly | trailing (tie on requirements with C1, broken by cost; wins if every state change becomes needed) |
| A3 | Triggered disturbance recorder with pre/post-trigger ring (COMTRADE / TwinCAT Scope): ring of the last N cycles; the run-enabled edge or any block to SAFE/ERROR | | | | merged into C3: same frozen pre/post window |
| A4 | Delivery: OPC UA-style Alarms & Conditions per block, a machine-stopped event with associated values, ConditionRefresh | R1, R4, R5b; one alarm vocabulary for HMI and log | Retain/ack/refresh semantics; a server-side 'ack' next to the safety PLC's ErrorAcknowledgement invites confusion; medium-high | costly | trailing (tie on requirements, broken by cost) |
| A5 | Delivery: birth certificate (names, types, aliases) plus report-by-exception stream (Sparkplug B) | R1, R2, R5b | No edge capture: a stalled or merged stream loses the edge cycle (R4) unless buffered (= A2) or held (= C1); low-medium | costly | trailing (R4) |
| A6 | Naming: load an engineering export (Safety Editor XML or ENI) and join names to the read mapping | R2, R6 (drop in the new export) | XML parser; export format unverified; the export must ship with every rebuild; low-medium | cheap | trailing (tie with C7 on requirements, broken by cost: no export ships with a rebuild, user 2026-12-03) |
| A7 | Naming: read names from the device (CoE SDO Information) | R6 (nothing to maintain) | Unverified; the EK1960 and TwinSAFE manuals show FB info-data names only in TwinCAT's I/O tree (`docs/devices/ek1960/twinsafe-logic-fb_en.pdf` §3.2.4), no CoE index for them | cheap | trailing (R2 unknown) |
| A8 | Delivery, inverted: read the EK1960's Diagnosis History (0x10F3) by SDO after the edge | Device timestamps independent of cycle and client latency | Unverified that FB trips appear there; not block state/diag (R1); acyclic SDO reads, ETG.1020 decoding; medium | cheap | trailing (R1) |
| C1 | Delivery: dedicated block-status service: cycle-stamped Get/Watch of every block's name, state, diag; a latched stop record captured in the cycle of the falling edge (block values + that cycle's 29 status bits + cycle + sequence number), held until the next edge; the server logs both. Joins A1 (PackML StopReason) and B1 (COMTRADE trip record): same in-cycle latched record, C1 adds the live view | R1, R4, R5b; R2/R6 with a naming option | New proto + service impl + driver capture + Python wrapper + panel view; medium (size of the distancesensor plane) | costly (QC app code depends on it; lockstep releases allowed) | leading (tied with C2b and C6b on requirements; chosen by the user, 2026-12-03) |
| C2 | Delivery: blocks as a third value kind on the Signal plane (Describe lists them, Watch streams them); best variant C2b adds a held stop record served on the plane | R1, R5b; R4 only with the held record (C2b) | Adds a value kind and a cycle stamp to signal.proto (wire-compatible in proto3: a third `oneof` field and `Kind` value); every client that branches on kind must handle the new one; medium-small | costly | runner-up (as C2b; tied with C1 on requirements; user preferred C1, 2026-12-03) |
| C3 | Delivery: post-mortem ring of the last ~1 s of the EK1960 image, frozen around the edge into numbered dumps. Joins A3 (disturbance recorder) and B3 (post-mortem buffer): same frozen pre/post window | R4 with margin; context before/after the edge | No live view (R1 needs another plane); ring, dump store, bulk RPC; medium-large | costly | trailing (R1) |
| C4 | Delivery: blocks as faults in the existing fault history; the edge as a LIFECYCLE_EVENT carrying the cycle's image | R4; reuses Faults.GetFaults and the log path | Current state only implied by Active/Cleared, STOP/START not faults; absence needs `stale`; small-medium | cheap-costly | trailing (R1, R5b) |
| C5 | Delivery: generic raw process-image plane (entry catalog + cycle-stamped image stream); clients decode | R1, R2 (best variant: the catalog carries names); generic for any device | Every consumer incl. the server log needs a decoder; names joined client-side; small server, medium client | costly | trailing (R4) |
| C6 | Delivery: Diagnostics.Read sections `twinsafe.fb` (live) and `twinsafe.trip` (held edge copy) | R4, R5b; reuses device inventory; best variant C6b serves the live and held copies outside the permit, which bounds bus traffic and is not needed for copies of the cyclic image (R1) | As is: reads share one permit and concurrent reads are refused (`diagnostic_request.rs:194`, `Error::Busy`), so polling clients collide. C6b: no proto change (Value carries raw bytes + text), but poll only (no Watch), raw bytes clients decode, and a cyclic source inside a plane documented as on-demand acquisition; small | cheap | runner-up (as C6b; tied with C1 on requirements; user preferred C1, 2026-12-03) |
| C7 | Naming: block names from the safety project, not code: a block table in the machine file (each block's name with its state and diag entries), cross-checked against the read PDO mapping at init; variant C7-XML loads a Safety Editor XML export (see A6). Joins B8 (self-describing config with version stamp) for the TOML variant | R2, R6 (config change and restart only) | Small for TOML; the table must be kept in step with each project rebuild by hand | cheap (internal config format) | leading (naming) |
| C8 | Delivery, inverted: the server judges the stop cause (first-out) and publishes a verdict record | R4 by construction; one verdict for all consumers | Moves the QC app's cause logic into the server; no live block table (R1 needs another plane); can be added later on top of C1 | cheap | trailing (R1) |
| X1 | Do nothing / change the process: commissioning uses TwinCAT's online view of the info data; the QC app shows only the status bits | Nothing to build | QC app, panel and server log cannot see block states (R1) | cheap | not applicable (R1, must) |
| X2 | Existing library: an OPC UA server inside the machine server (async-opcua, MPL-2.0, fork of locka99/opcua) exposing blocks as nodes with events | R1, R4 (event with snapshot), R5b | A second client protocol and client stack beside gRPC for the QC app and panel; large | costly | trailing (tie on requirements, broken by cost; against the gRPC client API in place) |
| X3 | Documented route: Beckhoff documents linking FB info data in the TwinCAT I/O tree to PLC variables (`twinsafe-logic-fb_en.pdf` §3.2.4); there is no documented route for a non-TwinCAT master beyond mapping the info data into the process image, which the project already does | — | — | — | not an option here (no TwinCAT PLC); recorded for completeness |
| X4 | Naming fallback: blocks named by position (`FB1`…) with no name source | R6 | Names only in the QC app (R2) | cheap | trailing (R2) |

| X5 | Device-side first-out: the safety project latches which block tripped first (an extra standard output or info entry), combined with any live plane. Split out of C8 after the bias check | The cause is judged on the device, with no server capture code; immune to frame timing (H11) | Gives the first cause, not every block's values at the edge (R4 as worded); needs a safety-project change by the safety team, outside this repo | cheap in the repo; the project change is theirs | trailing (R4 as worded); comes back if R4 is reworded to the cause |
| X6 | Cycle-stamped live view only, no edge record, relying on the latched block State | R1, R5b; smallest | The 29 live bits and Diag at the edge are lost to a slow client (R4) | cheap | trailing (R4) |

## Design-space map
The options split along two independent axes, so a design is one choice from each:
- **Delivery and edge capture** (who copies the edge cycle's values, and how clients get live and edge values): in the server's cycle into a held record (C1, C2b, C4, C6, C8, B2), in a buffered gap-free stream (A2), in a frozen window (C3), in the client from a pushed or replayed event (B4, B6, A5, B7), or on the device (A8), or not at all (X1).
- **Naming source** (where block names come from): the machine file (C7), an engineering export (A6), the device (A7), nowhere (X4).
Cells checked for missing options: "edge captured by the safety PLC itself" (a latched first-out output in the TwinSAFE project) is the inverted variant listed under C8; it needs a safety-project change outside this repo and adds no client view (R1), so it gets no row of its own. "Names compiled into code" fails R6 by definition and is not listed.

## Matrix
Delivery and edge capture (R2 and R6 depend on the naming axis and are scored there; ✓ means the plane can carry server-supplied names).

| Option | R1 | R4 | R5b | R2 (carries names) | ✗ or ~ |
|---|---|---|---|---|---|
| *priority, verified* | must, yes | must, yes | should, yes | should, yes | |
| C1 | ✓ | ✓ | ✓ | ✓ | — |
| C2 (as is) | ✓ | ~ | ✓ | ✓ | ~ R4 |
| C2b | ✓ | ✓ | ✓ | ✓ | — |
| A2 | ✓ | ✓ | ✓ | ✓ | — |
| A4 | ✓ | ✓ | ✓ | ✓ | — |
| X2 | ✓ | ✓ | ✓ | ✓ | — |
| C3 | ~ | ✓ | ✓ | ✓ | ~ R1 |
| C4 | ~ | ✓ | ~ | ✓ | ~ R1, ~ R5b |
| C5 | ✓ | ~ | ✓ | ✓ | ~ R4 |
| C6 (as is) | ~ | ✓ | ✓ | ✓ | ~ R1 |
| C6b | ✓ | ✓ | ✓ | ✓ | — |
| C8 | ~ | ✓ | ✓ | ✓ | ~ R1 |
| A5 | ✓ | ✗ | ✓ | ✓ | ✗ R4 |
| A8 | ✗ | ~ | ? | ? | ✗ R1, ~ R4 |
| B2 | ~ | ✓ | ✓ | ✓ | ~ R1 |
| B4 | ✓ | ✓ | ✓ | ✓ | — |
| B6 | ✓ | ~ | ✓ | ✓ | ~ R4 |
| X5 (with a live plane) | ✓ | ~ | ✓ | ✓ | ~ R4 |
| X6 | ✓ | ✗ | ✓ | ✓ | ✗ R4 |
| B7 | ✓ | ~ | ✓ | ✓ | ~ R4 |
| X1 | ✗ | ✗ | — | ✗ | ✗ R1, ✗ R4 |

Naming source:

| Option | R2 | R6 | ✗ or ~ |
|---|---|---|---|
| *priority, verified* | should, yes | should, yes | |
| C7 (machine file) | ✓ | ✓ | — |
| B8 (C7 + version stamp) | ✓ | ✓ | — |
| A6 (export file) | ✓ | ✓ | — |
| A7 (device) | ? | ✓ | ? R2 |
| X4 (positions) | ✗ | ✓ | ✗ R2 |

## Evaluation
Ties on requirements are broken only by cost, said as such.

**Delivery**
- **C1, C2b, C6b (tied on every requirement; corrected after the rejection check).** None fails a requirement, and the costs that separate them are covered by no requirement, so the choice rests on question 9. C1: a new typed plane (proto, service, Python wrapper); medium. C2b: one name-addressed plane for everything; adds a value kind and a cycle stamp to signal.proto, wire-compatible, but every client branching on kind must handle the new kind; medium-small. C6b: no proto change; live and held copies as Diagnostics sections served outside the bus-traffic permit; poll only, raw bytes decoded by each client, a cyclic source in a plane documented as on-demand; small. All three share H1-H9.
- **A2 (trailing, tie broken by cost).** Same cells as C1. Scenario it serves that C1 doesn't: a client that must see every intermediate state; R3 asked for that and was dropped ("current state enough"). Best variant: per-client queue sized for 560 ms (~56 cycles). Its extra costs (per-client queues, resume, client snapshot+delta) are covered by no requirement, so only the tie-break applies. Comes back if R3 returns.
- **A4 (trailing, tie broken by cost).** Same cells as C1. Adds retain/ack/refresh; a server-side acknowledge next to the safety PLC's own `ErrorAcknowledgement` (which must never be sent automatically) invites confusing the two. Cost only.
- **X2 (trailing, tie broken by cost).** Same cells as C1. A second protocol and client stack beside gRPC for the QC app and panel. Cost only.
- **C3 (trailing, ~ R1, must).** R1: "the QC app, the debug panel and the server's log can each see every block's current state". Scenario: the HMI shows a block in ERROR while the cell idles with no trip; C3 only has frozen dumps, so the HMI has no current table. Checked against other requirements: R4 is met with margin. Best variant: C3 + C1's live view = C1 plus a pre/post window, which no requirement asks for. Leader's cells: all ✓.
- **C4 (trailing, R1, R5b).** Scenario: a block in STOP or START (not a fault) is invisible as a fault, so "current state" is only implied by Active/Cleared; absence needs `stale` rather than state 0. Best variant: faults for ERROR/SAFE only, plus C1 for the table, which is C1 plus a fault feed (could be a later addition). Leader's cells: ✓ where C4 has ~.
- **C5 (trailing, R4).** R4: "a client can see the block states and diagnosis exactly as they were in that cycle". Scenario: the QC app reconnects just after the edge; a stream that only flags the edge cycle in passing has nothing to give it (as B6). Decoding in every consumer is a cost no requirement covers, not an R1 failure (corrected after the rejection check); the best variant's catalog carries names, so R2 holds. Best variant with a held edge copy: tied with the leaders, then decoder-in-every-client cost breaks the tie. Leaders: ✓.
- **C6 as is (~ R1).** Scenario: the QC app and debug panel poll at the same time; Diagnostics reads share one permit and a concurrent read is refused (`diagnostic_request.rs:194`, `Error::Busy`; test `concurrent_reads_are_refused_and_provider_errors_are_not_success`). Best variant C6b avoids it (the permit bounds bus traffic, `diagnostic_request.rs:2`, and copies of the cyclic image need none) and ties with the leaders.
- **C8 (trailing, R1).** Scenario: the HMI wants the current table while idle; a verdict record has none. (Moving the QC app's stop-cause logic into the server is a cost no requirement covers: tie-break only.) Best variant: add a verdict on top of C1 later. Leader: ✓.
- **A5 (trailing, R4).** Scenario: the client stalls 560 ms across the edge; report-by-exception merges or drops the edge cycle. Best variant: buffered (= A2) or held (= C1). Leader: ✓.
- **A8 (trailing, R1).** Scenario: the HMI needs per-block state; the device's diagnosis history holds messages, not FB state/diag, and it is unverified that FB trips appear there. Leader: ✓.
- **B2 (trailing, R1).** Scenario: as C3, no current table; plus a clear rule with three consumers. Leader: ✓.
- **B4 (trailing, tie broken by cost; corrected after the rejection check).** A complete, cycle-stamped event list lets a client rebuild the edge cycle exactly while the events are retained, so R4 holds. Costs no requirement covers: replay logic in every client and an event ring with cursors, beyond what R3's drop asked for.
- **B6 (trailing, R4).** Scenario: the QC app reconnects just after the edge and never sees the event. Best variant: plus a last-event getter = C1. Leader: ✓.
- **B7 (trailing, R4).** Scenario: a second trip before anyone re-arms is lost; three consumers contend over re-arm. Leader: ✓.
- **X5 (trailing, R4 as worded).** R4: "a client can see the block states and diagnosis exactly as they were in that cycle". A first-out latch names the first block, not every block's values. Returns if R4 is reworded to "the stop cause is judged on values from before anything reset" (bias check), where it is immune to H11. Leaders: ✓ as worded.
- **X6 (trailing, R4).** Scenario: S12 pressed and released within the QC app's 560 ms gap; the block State stays latched, but the live bits and Diag of the edge cycle are gone. Leaders: ✓.
- **X1 (not applicable, R1 must).** Nobody but a TwinCAT laptop sees the blocks.

**Naming**
- **A6 (runner-up).** Same cells as C7. Costs an XML/ENI parser and depends on an export format not checked here, and on the export shipping with every rebuild. Wins if the safety team exports XML or ENI with each rebuild anyway; then no hand-kept table can drift.
- **A7 (trailing, R2 unknown).** The manuals show info-data names only in TwinCAT's I/O tree and give no CoE objects for them (`twinsafe-logic-fb_en.pdf` §3.2.4; `ek1960_en.pdf` CoE list). Comes back if a CoE upload on the rig shows project names.
- **X4 (trailing, R2).** Names would live in the QC app.

**Harms of the leading design (C1 + C7), a few steps ahead**
- H1 *Overwritten stop record.* A second falling edge before a client reads replaces the record. The sequence number lets a client see it missed one; keeping the last N is a cheap extension. Open question 7.
- H2 *Hard-wired trigger.* If the driver hard-codes "0x7000:01 falling" as the trigger, a project that moves `saf_run_enabled` breaks R6. The trigger must be named in the machine file like the blocks.
- H3 *Restart loses the record.* The record lives in memory; a server restart after a stop loses it. Open question 8.
- H4 *Entry shape unknown.* The info data may be one 24-bit entry per block or separate State and Diag entries (the 2026-11-17 bench project had `0xF188:01` 8 bits and `0xF18C:01` 16 bits for one block). The machine-file table must say which entries form a block; the real mapping is in the server's start-up log (it lists every entry since `73d3126`). Open question 6.
- H5 *Drift between table and project.* A rebuilt project with the old table must be refused at start-up by name (as the counts are), not served with wrong names.
- H7 *No record when the EK1960 drops out.* On a failed or incomplete exchange the drivers are not run and the image keeps the last good values; after a bounded number of failures the loop gives up (`server/lib/src/ethercat.rs`, `match exchange`, ~lines 527-575, read 2026-12-03). So the trigger never falls in the driver, and step 6 of the spec's order ("safety PLC offline") cannot come from a stop record: it must come from the bus status, which clients already watch (`Bus.WatchStatus`). Found by the draft's stress test.
- H8 *Stale RUN while the exchange fails (R5b).* The same code path leaves the driver's last table in place, so a table served from the driver alone reads RUN during an outage. The plane must report UNDEFINED while the bus is not exchanging, from the bus status, not only from the driver.
- H9 *Record depends on named status bits.* The stop record's 29 bits are only useful by name, so it depends on the separate I/O work binding them to signal names in the machine file (Situation: scope). Found by the draft.
- H10 *Silent wrong names after a rebuild (R6).* The EK1960's info data does not count toward the project CRC (`docs/devices/ek1960/ek1960_en.pdf`, "Info Data", ~text line 2906), so a rebuild that renames or reorders blocks but keeps 7×24 bits passes any mapping check and serves the old names. Applies to every naming option except one read from the project itself (A6). Found by the bias check.
- H11 *Frame timing (R4).* Unverified whether a block's State change lands in the same frame as the fall of `saf_run_enabled`, or a safety cycle later. If later, an exact edge-cycle copy can miss the cause; a copy of the edge cycle plus a few cycles after it (a short post-window, as C3) would not. Found by the bias check. Open question 11.
- H6 *Generic/PolyMX split.* The plane is an EK1960 device capability and the names are machine configuration, so it fits the generic part; nothing PolyMX-specific in code.

**Reversibility.** The client API is *costly* to reverse (QC app code builds on it), not one-way: client and server are released in lockstep. The naming source is *cheap*: an internal config format, swappable for an export file later without touching the API.

## Open questions
1. Answered 2026-12-03: QC app (stop cause, HMI), debug panel, server log.
2. Answered 2026-12-03: info data only.
3. Answered 2026-12-03: yes, exact edge cycle (R4 must).
4. Answered 2026-12-03: needed for commissioning.
5. Answered 2026-12-03 via R6: design for no code change on project changes (should).
6. Answered 2026-12-03: separate State (8-bit) and Diag (16-bit) entries per block, as on the bench (H4 settled: the table names both). Was: is each block one 24-bit info-data entry, or separate State and Diag entries, in the rig's mapping? Decides the machine-file table's shape (H4).
7. Answered 2026-12-03: latest only, with a sequence number (R8).
8. Answered 2026-12-03: in memory is fine (R9 won't).
9. Answered 2026-12-03: C1, a new typed Safety service (user's preference among three options tied on requirements). Was: which plane: a new typed safety plane (C1), the Signal plane extended (C2b), or Diagnostics sections with no proto change (C6b)? They tie on every requirement; decides the leader.
10. Answered 2026-12-03: no export ships with a rebuild, so C7 leads naming. Was: does the safety team export the project (Safety Editor XML or ENI) with each rebuild? Decides C7 vs A6.
11. Answered 2026-12-03: keep R4 as "exactly the edge cycle"; H11 stays a known gap (a post-window can be added if the State lags). Was: does a block's State change land in the same frame as the fall of `saf_run_enabled`? Should R4 stay "exactly the edge cycle", or become "the stop cause is judged on values from before anything reset, the same for every client" (bias check)? Decides X5 and a post-window variant.
(R3, R7 dropped and R5 replaced by R5b on 2026-12-03; see rounds file.)

## Sources
| Claim | Source (URL or `file:line`) | Date | Reliability |
|---|---|---|---|
| INFODATA_FB_3 layout, states, diag bits, stop-cause order | safety spec artifact https://claude.ai/artifact/HPAG7bjk1NaUUDipXbMXH4 | 2026-12-03 | author's document, not verified in TwinCAT |
| Failed exchange: drivers not run, image keeps last values, loop gives up after a budget | `server/lib/src/ethercat.rs` ~527-575 | 2026-12-03 | code |
| Diagnostics reads share one permit; concurrent reads refused | `server/lib/src/diagnostic_request.rs` (tests) | 2026-12-03 | code |
| FB info-data names appear only in TwinCAT's I/O tree; no CoE objects documented for them | `docs/devices/ek1960/twinsafe-logic-fb_en.pdf` §3.2.4; `ek1960_en.pdf` CoE list | 2026-12-03 | vendor manual; second source: web search found none either |
| async-opcua licence MPL-2.0, fork of locka99/opcua | https://docs.rs/crate/async-opcua/0.18.0/source/README.md ; https://gitee.com/gyb98/async-opcua | 2026-12-03 | unverified (mirror; official repo not checked) |
| Entries readable by index:subindex | `server/lib/src/drivers/ek1960.rs` `input_value` | 2026-12-03 | code |
| Client latency 12–20 ms, 560 ms worst | `decisions.md` 2026-11-03 | 2026-11-03 | measured, user's log |

## Rounds
- Round 1 (2026-12-03): 3 generators, 24 options + 6 own; leader first C1 + C7, then after the rejection check a three-way tie C1 / C2b / C6b on requirements (question 9); naming C7 leads, A6 runner-up; bias check added X5, X6, split B8, H10, H11.
- Round 2 (2026-12-03): answers only; R8 (should) and R9 (won't) added, no option's cells change; C1 chosen among the tie, C7 leads naming (A6 trails: no export). No new requirement that moves the ranking: stop condition reached.

## Round checklist
Checklist:
- [x] Log (first round): its path in the report; new or resumed, and what was outdated (new; `safety-function-block-status.md`)
- [x] Problem (first round): confirmed by the user (the line in *Problem*)
- [x] Scope: split, widened or unchanged (unchanged; two axes (delivery, naming) kept in one log, see design-space map)
- [x] Requirements: new or changed ones, each a need (no mechanism) with reason, source, priority and verified
- [x] Replaced requirements: new IDs, old rows moved; options re-checked from the old matrix column (R5 → R5b; no matrix yet)
- [x] Written requirements: evidence found for each (commit, decision log) (all current requirements come from the user (2026-12-03); none from docs)
- [x] Deciding unverified requirements: asked this round, or assumptions after "can't answer" (R2, R5, R7 asked in problem formulation)
- [x] Options: added, by the categories of Phase 3 (do nothing X1, user's O1, documented route X3, library X2, others via generators, project C*, simplest X6, radical C8/X5/A8)
- [x] Searches: recorded in the round's entry; or "no web search", said in the report
- [x] Deciding claims: cross-checked against a second source, or marked unverified (A7 manuals + web; async-opcua unverified)
- [x] Matrix: updated
- [x] Rejection records: one per trailing or not applicable option (scenario, best variant, leader's cells compared)
- [x] Harms: scenarios for the leading option (H1-H11)
- [x] Reversibility: every option rated; one-way means extra stress-testing, said in the report (API costly, naming cheap; none one-way)
- [x] Draft and stress test: of the leading option; the draft's path in the report (safety-function-block-status.draft/)
- [x] Bias check: findings in the log and the report; or "not independent"
- [x] Rejection check: findings in the log and the report; verdicts corrected
- [x] Ranking change: recorded
- [x] Report: what changed, recommendation, runner-up, must rejections, the checks' findings
- [x] Questions: deciding unverified ones first, ordered by ranking impact, through the question tool, remarks last (Q9, Q11, Q6 first; Q7, Q8, Q10 follow-up)
- [x] Pushback: if the user picked a worse option, asked what makes it better (n/a: no pick yet)

## Decision
Reviewed (2026-12-03: user, "looks right")

**Choice.** C1 + C7: a new `Safety` gRPC service serving the EK1960 function blocks by name, with a held stop record, and the block names in a table in the machine file.
- The machine file declares the safety blocks: the EK1960's ring position, the trigger signal (the input whose fall starts a stop record; `SafetyActive` today), and per block its name and its State (8-bit) and Diag (16-bit) entries. At start-up the driver checks every entry against the mapping it reads and refuses to start, naming the block, if one is missing or the wrong width.
- Every complete cycle the driver builds the block table (cycle, time, per block name/state/diag). In the cycle in which the trigger signal falls, it copies that table and the cycle's standard input bits (by their signal names) into the stop record, numbered from 1 since start-up; a newer record replaces it.
- While the bus is not exchanging, or before init, the service reports every block as UNDEFINED (from the bus status, not the driver's last table).
- `Safety.Get`/`Watch` serve the table (Watch may merge changes); `GetStop`/`WatchStops` serve the record. The server logs every block state change and every stop record.

**Why** (each on a requirement the user confirmed):
- R1 (must): one plane serves the QC app, the debug panel, and the server log reads the same table in-process.
- R4 (must): the copy is made in the server's cycle, so client latency (12–20 ms, gaps to 560 ms) cannot change it.
- R8 (should): the sequence number shows a replaced record.
- R5b (should): UNDEFINED from the bus status covers H8.
- R2, R6 (should): names come from the machine file, so a project change is a config change and a restart.
- Among C1, C2b and C6b, which tie on every requirement: the user's preference for a separate typed plane (2026-12-03).

**Rejected.**
- C2b (Signal plane) and C6b (Diagnostics sections): tied on requirements; the user preferred C1.
- A2, A4, B4, X2: tied on requirements, more costly (per-client queues; alarm ack semantics; replay in every client; a second protocol).
- C3, C4, C8, B2 (~ R1, must): no current block table. A8 (✗ R1). C5, A5, B6, B7, X5 (~/✗ R4 as worded). X6 (✗ R4). X1 (✗ R1, must).
- Naming: A6 (no export ships with a rebuild), A7 (names not on the device per the manuals), X4 (✗ R2). B8's version stamp left out: no client caches names.

**Known gaps.**
- H10: info data is outside the project CRC, so a rebuild that renames or reorders blocks but keeps the layout serves the old names; the table must be updated with every rebuild, by hand.
- H11: unverified whether a block's State change lands in the same frame as the trigger's fall; R4 stays "exactly the edge cycle" (user); check on the rig.
- H7: when the EK1960 drops out no stop record is made; "safety PLC offline" comes from the bus status (`Bus.WatchStatus`).
- H9: the record's status bits carry names only once the separate I/O work binds them in the machine file.
- Rebuild v3's info-data CoE indexes are not known until the server runs against it (it logs every entry).
- R9 (won't): records are lost on restart.

**Changes after the review (2026-12-03).** The safety project's owner (from the project file, not read from the device): each block is one 24-bit `INFODATA_FB_3` entry in PDO 0x1BF8 (State bits 0–7, Diag bits 8–23), entries 0x7000:01–07, the same index as the standard inputs in 0x1BF0; address them as "PDO 0x1BF8, entry n". This overturns open question 6's answer (separate State and Diag entries, from the old bench project) and H4. The choice (C1 + C7) stands; the table changes shape: each `[[safety.block]]` names its entry number in the `[safety]` table's PDO (user: "explicit entry per block"). The standard signals are now found inside PDOs 0x1BF0/0x17F0 (user), and the start-up log lists each assigned PDO with its raw mapping values, as the owner asked.

**Change after the rig run (2026-12-03).** The device's own mapping (start-up log on the rig) overturns the owner's message, which was worked out from the project file: the standard signals are one packed entry each, `0xF688:00` (32 bits, in 0x1BF0) and `0xF788:00` (8 bits, in 0x17F0); each block's state `0xF188:0E-14` (8 bits) and diagnosis `0xF18C:0E-14` (16 bits) are separate entries in PDO 0x1BF1; device status `0xF100:01-02` in 0x1BFF. No object index repeats, so the PDO-based addressing was dropped (user) and the table is back to step 1's shape: each block names its `state` and `diag` entries. Counts are the entries' widths, `inputs = 32`, `outputs = 8` (user). The block order 0E-14 = S11, S12, S15, S16, Robot, LightCurtain, Door is assumed (user: verify on the rig by tripping each block).

**Open child decisions.** None. A server-side verdict (C8) or device-side first-out (X5) can be added on top later.

Decision checklist:
- [x] Stop condition: no new requirements, no ranking change, nothing deciding left unverified (H11 is a known gap by the user's choice)
- [x] Why and Rejected: each on a requirement the user confirmed; confirmed by the user
- [x] Known gaps and open child decisions: listed in *Decision*
- [x] Documentation: updated where the rule takes effect; overstated requirements corrected; commit message proposed (plan step 1: `docs/guide/machine-toml.md`, with R6 as "so a project change is a change to this file" and gap H10 stated)
- [x] Out of scope: noted where open work is kept
- [x] Overview: choice, pros and cons, rejected, gaps, plan, files
- [x] Review: in open chat; nothing implemented before it
