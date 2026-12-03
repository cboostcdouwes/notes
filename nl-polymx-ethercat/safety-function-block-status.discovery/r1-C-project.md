# Round 1, generator C: the own field with the project's code and docs

## Reformulations
- In this project's terms: a new evidence source for the EK1960. Its whole input image is copied every cycle into `input_image` (`server/lib/src/drivers/ek1960.rs:389-404`, `take_inputs`) and readable by entry (`input_value`, ek1960.rs:339), but no gRPC plane carries it and it has no cycle stamp (`update` ignores `_cycle`, ek1960.rs:461; cycle passed at `server/lib/src/ethercat.rs:543-548`). The tokio `watch` merges changes, so a slow client loses the exact edge cycle's value.
- Distant fields: ISA-18.1 first-out annunciation, DeltaV FIRST_OUT; CERN LHC post-mortem buffer; SOE recorder; OPC UA A&C with ConditionRefresh; TwinCAT EventLogger alarms with arguments; EtherCAT Diagnosis History 0x10F3.
- Wider: a general cycle-stamped, named process-image plane for any device.
- Narrower: one "why did it stop" record: 7 blocks' state and diag plus 29 status bits at the falling edge.
- Inverted: the server or the safety logic decides the first-out cause; or rely on latched block states and capture only diag and live bits.

## Worked-out options

C1. Dedicated `SafetyBlocks` gRPC service with a cycle-stamped consistent snapshot plus a held "last trip" record: snapshot carries `cycle`, `acquired_mono_ms`, `age_ms` (pattern from `server/proto/distancesensor.proto`, `client/ethercat_client/sample_clock.py`), per block name/state/diag, and the 29 status bits; the driver builds it in `update`, finds blocks by entry index/subindex; on the falling edge of 0x7000:01 it copies that cycle's snapshot into a trip slot never merged away; `Get`, `Watch` (merging, as `Signal.Watch`, `server/src/signal_impl.rs:189`) and `GetLastTrip`; state 0 while not in OP. Cost: medium, about the size of the distancesensor plane.
C2. Show the blocks on the existing name-addressed Signal plane (`server/proto/signal.proto`): a third value kind `block {state, diag}`, Describe lists blocks in group "Safety", `Value` gains `cycle`, SafetyActive's Watch message carries the edge cycle's block values; names from config or subindex defaults. Cost: medium-small; breaking change to signal.proto; widens the signal table's meaning.
C3. Post-mortem ring buffer (CERN LHC post-mortem): the driver keeps the last N cycles (~1 s) of the EK1960 input image stamped with cycle numbers; the window around the edge is frozen into a numbered dump; clients list and fetch dumps and decode with the catalog; reuse the header/batches/complete pattern of `server/proto/faults.proto`, `docs/ERROR_CHANNEL_DESIGN.md:54-95`. Sources: https://indico.cern.ch/event/9340/contributions/2121717/attachments/1102553/1572828/Post-mortem_acquisition_triggering.pdf ; https://arxiv.org/pdf/1608.03113. Cost: medium-large.
C4. Feed the blocks into the existing fault history (`server/lib/src/continuous_faults.rs:34` `Observation`, `:138` `observe`; `server/lib/src/faults.rs:153`): each block not in RUN becomes an Active fault keyed by block name (namespace "twinsafe.fb"), `diagnostic_code` = state, `raw_data` = state+diag; the edge becomes a `LIFECYCLE_EVENT` whose `raw_data` (faults.proto field 18) holds the edge cycle's image; clients read `Faults.GetFaults`, the log gets it via the collector path. Weak: current state only implied by Active/Cleared; state 0 needs `stale`. Cost: small to medium.
C5. Generic raw process-image plane: one RPC returns any device's entry catalog (index, subindex, bit offset, bits; `input_entries`/`output_entries`, ek1960.rs:129-135), a stream sends `{cycle, image bytes}` with the edge cycle flagged or never merged; the Python client decodes blocks with a shared decoder; names joined from config or export. Cost: small server, medium client; every consumer including the log needs the decoder.
C6. On-demand Diagnostics section (`server/proto/diagnostics.proto`, `Diagnostics.Read`; `docs/ERROR_CHANNEL_DESIGN.md:96-117`): the EK1960 registers a `twinsafe.fb` section (one `Value` per block with name, raw bytes, text) with `sampled_at_ms`, and a `twinsafe.trip` section with the copy held from the falling edge; reuses device inventory and collector state. Poll, not stream; the log needs a separate hook. Cost: small.
C7. Block names from the safety project, not code: load a TwinCAT 3 Safety Editor XML export at start-up (https://download.beckhoff.com/download/Document/automation/twinsafe/twincat3-safety-editor_xml-import_export_en.pdf), or a `[[safety_block]]` table in `config/machine.toml` keyed by info-data subindex; `adopt` (ek1960.rs:157) cross-checks against the read PDO mapping and refuses a mismatch by name. Pairs with C1–C6. Cost: small for TOML, medium for XML (format unverified, must track each rebuild).
C8. Inverted: the server makes the cause-of-stop judgement (ISA-18.1 first-out, https://predig.com/indicatorpage/isa-alarm-sequencing-nutshell ; DeltaV FIRST_OUT, https://emerson.com/documents/automation/white-paper-advanced-alarming-modules-deltav-en-57740.pdf): on the edge the server records which blocks were not RUN and which status bits were set, and publishes one stop-cause record (names, states, diags, cycle, time); variant: a first-out latch in the TwinSAFE logic. Cost: small to medium; moves part of the application's cause logic into the server.

## Other titles (not worked out)
- `Bus.WatchStatus` extended with a safety block section (`server/proto/bus.proto`, `bus_impl.rs:199`).
- An Io-plane enum per block (code change per project change).
- Change-only event stream with per-subscriber bounded queues, sequence numbers and a gap flag.
- Stream message flagged "never merge" for the edge.
- Server logs block changes as structured JSON; clients tail the log.
- EK1960 Diagnosis History (0x10F3) as a Diagnostics section.
- OPC UA A&C-style retained conditions plus ConditionRefresh RPC.
- TwinCAT EventLogger-style events with arguments.
- Names from CoE objects on the device (unverified).
- Names fall back to "FB<subindex>" (drops R2).
- Rely on latched block state; capture only diag and live bits at the edge.
- Same-host shared-memory seqlock of the image (departs from gRPC).
- SOE recorder queried by time window.
- Safety project maps "group info data" for a coarser cause.

## Sources
- Repo: ek1960.rs:129-157, 339, 389-404, 461-472; ethercat.rs:543-548; signal_impl.rs:189-246; faults/diagnostics/distancesensor/signal/bus protos; continuous_faults.rs:34, 138; docs/ERROR_CHANNEL_DESIGN.md:36-117; docs/knowledge/debug-panel.md (DP-02/03); config/machine.toml:49-55, 141-146.
- Web: TwinSAFE Logic FB manual https://download.beckhoff.com/download/Document/automation/twinsafe/twinsafe-logic-fb_en.pdf ; EK1960 manual https://download.beckhoff.com/download/document/automation/twinsafe/ek1960_en.pdf ; TwinSAFE Loader https://download.beckhoff.com/download/Document/automation/twinsafe/twinsafe_loader_en.pdf ; OPC UA ConditionRefresh https://reference.opcfoundation.org/specs/OPC-10000-9/5.5.7 ; TC3 EventLogger https://download.beckhoff.com/download/Document/automation/twincat3/TC3_EventLogger_EN.pdf ; 0x10F3 https://infosys.beckhoff.com/content/1033/elm3xxx/4279305995.html
