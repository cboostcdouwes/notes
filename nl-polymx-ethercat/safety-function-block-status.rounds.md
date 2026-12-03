# Safety function-block status for clients: rounds

## Replaced requirements
| # | Requirement | Reason | Source | Replaced by (round) |
|---|---|---|---|---|
| R5 | Absent data (EK1960 not in OP, before init) is never shown as a valid state | A stale RUN would hide a stop | spec *General rules*; generic R7 (proposed) | R5b (problem formulation): state 0 is enough |

## Dropped requirements
| # | Requirement | Why it isn't one (user's reason) | Source | Round |
|---|---|---|---|---|
| R3 | A client learns of a state change without missing short-lived states | Clients only need the current state; brief intermediate states may be missed | user, 2026-12-03 ("current state enough") | problem formulation |
| R7 | Existing clients keep working unchanged | Client and server are released in lockstep; a breaking change with an API_VERSION bump is acceptable | user, 2026-12-03 ("lockstep is fine") | problem formulation |

## Round 1
Generators A (automation field), B (trip recorders from other fields), C (project code and docs) gave 24 options; reports in `safety-function-block-status.discovery/`. Added own rows X1 (do nothing), X2 (OPC UA library), X3 (documented route: none for a non-TwinCAT master), X4 (positional names). Merged C1←A1, B1; C3←A3, B3; A2←B5; C7←B8 (B8 split out again after the bias check).
Draft of C1 + C7: `safety-function-block-status.draft/` (safety.proto compiled with grpc_tools; stop_cause.py runs the spec's six-step order on five scenarios, all correct; a record is ~250 bytes). It found H7 (no record when the EK1960 drops out: drivers are not run on a failed exchange), H8 (stale RUN during an outage), H9 (record needs named status bits).
Rejection check: C1's lead over C2b rested on an overstated cost (a new oneof member is wire-compatible); C5's R1 and B4's R4 cells stretched the requirements; C6's best variant (serve copies outside the permit) avoids its R1 failure; C8 had a reason with no requirement. All corrected: C1, C2b, C6b tie on requirements.
Bias check: R4 may hinge on frame timing (H11); info data is outside the project CRC, so names can go silently wrong (H10); R5b reworded to its need; R1 counts the in-process log as a consumer (kept: the user named it); missing options X5 (device-side first-out) and X6 (live view only); B8's version stamp split from C7; record lifetime not stated (questions 7, 8).
Searches: web: async-opcua licence/maintenance (docs.rs, gitee mirror: MPL-2.0, unverified); EK1960/TwinSAFE FB info-data CoE objects (Beckhoff downloads; nothing beyond the manuals). Local: `docs/devices/ek1960/ek1960_en.pdf`, `twinsafe-logic-fb_en.pdf` (pdftotext); code: `ek1960.rs`, `ethercat.rs` cycle loop, `diagnostic_request.rs`, `signal_impl.rs`, protos.
