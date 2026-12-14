# Device support growth: frontier at a glance

2026-12-14, after round 2, the spike and its redraft. Nothing chosen. Tables and records are in `device-support-growth.md` (the log); this page
only says where to look and what the choice turns on.

## Where things are

| What | Where |
|---|---|
| Requirements with your answers | log, *Requirements* |
| Scores per design, and the scoring rules | log, *Matrix* |
| Frontier verdicts and what each design trades | log, *The frontier and the records (round 2)* |
| The spike: what ran, per requirement, where the interface did not fit, lost function | log, *The spike* |
| The spike's code, its hand-over and the three porting reports | `device-support-growth.spike/` (`HANDOFF.md`, `porting/`) |
| What the checks on the spike changed | log, *Independent checks (after the spike)* |
| The redraft: the spike with your four changes, what they closed and what they brought | log, *The redraft*; `device-support-growth.redraft/` (`README.md`, `porting/`) |
| Harms and reversibility per frontier design | log, *Harms ...*, *Reversibility* |
| First draft (O1's interface), run | `device-support-growth.draft/src/core_seam.rs`, `src/devices/`, `tests/run.rs` |
| Second draft (F3, bytes and call order), run | `device-support-growth.draft/src/blind_core.rs`, `src/parts.rs`, `tests/blind.rs` |
| All-Beckhoff scenario | `beckhoff-catalogue-coverage.md` |
| The same content for colleagues, for a wider group | `device-support-growth.overview-ethercat.md`, `device-support-growth.overview-wide.md` |

## What the choice turns on

Seven designs are on the frontier, in five positions. Each line is one way to weigh your shoulds:

| If you weigh | You get | And give up |
|---|---|---|
| D12 with the contract kept in the core, and the one form that ran with every device | O3 (your leaning: all drivers in the generic repo), O1 once a machine repo must bring its own | D13 stays "about as large as now"; D1, D9, D12 partly |
| The same, with the ring fixed at build time | K6: no registry, a ring the compiler checks | A rebuild per ring change, a binary per machine. Its ring type is not drafted; it stays on the frontier only through its unknown D9 |
| D9 by making a model a file | F1 or H3 (same cells) | D12 partly, D13: the core is edited per non-mapping class. Not run |
| D6 for all device code | H2 | D13; D6 is your "could, only if cheap". Not run |
| D6 for part of the device code | K5 | D13. Not run |

O2 (the prototype's closed enums) left the frontier with the spike: it was there through D5 alone, and the device
interface now has a seam for simulated devices that ran.

What your answers of round 2 settled:

1. **D13 counts all shared period code.** F3 (bytes and call order) stays dominated by O1: its contract becomes
   conventions or standard parts, and standard parts are shared code again.
2. **A machine repo bringing its own device is not needed now** (D16, a won't for now, on your gut feeling). That is
   O3 with the device crates inside the generic repo. O1 and O3 still score the same; nothing asks for O1's
   publication yet.
3. **D14 became D14b**: wiring from the machine file, the ring may be static. K6 (the ring as a Rust type) is no
   longer ruled out. It scores as O1 on every known cell; its D9 is unknown.

## What changed in the checks of round 2

The interim list had nine designs. Two independent checks found the scoring uneven; made even, K8 turned out to be
an add-on (a pin and a test kit fit every design), and F3 and K3 dropped behind O1. "K8 is the only design proven
with every device" is withdrawn: that mixed 0.0.5 (every device, not split) with the prototype (split, five
terminal models). Details: log, *Independent checks (round 2)*.

## What the spike showed

Every device of the current machine runs behind the device interface in one simulated ring built from 0.0.5's
machine files. Nothing ran on hardware. The log's section *The spike* has the list; what bears on the choice:

1. **No design adds a device class without a shared edit when the class brings a new kind of target** (D1 is ~ for
   every design but O2, which has ✗). Each family of this machine needed an edit of the port. This is the kinds
   child decision, now with evidence.
2. **The core was edited for the first drive, and is owed edits for the next three.** Those three were ported
   without touching the realtime crate because the agents were not allowed to; four of the misfits are
   workarounds inside a device. "A core that will not have to be changed beyond a certain point" is not reached
   after four families.
3. **The split's port can't carry part of what the 0.0.5 drivers offer** (a time per reading, the EK1960's stop
   record, change notification, counters, raw values, fault texts, supervision and fallback). This holds for every
   design of the seam, so it scores nowhere; it weighs on the split itself.

## What the redraft showed

The spike rebuilt on your "redraft the spike with all four", every device ported again, all tests pass, simulated
only. Not scored and not put to the independent checks (open question 13). What bears on the choice:

1. **D17 holds for names and groups.** No device source reads a signal's name, kind or group; the one leak left is
   the error text the binder hands back. Whether D17 also means the port's kinds is still open question 12.
2. **The core got fewer concepts, not fewer lines**: one list of parts, one binder, one command path, conditions
   as targets. The realtime crate grew slightly.
3. **Four of the spike's misfits closed, six stand**, and the redraft brought its own (a reference between two
   signals can't be a key; the ring is stated twice per test; what counts as a change is code in the port).
4. **Change notification is no longer lost function**, for levels, states and codes.

## What is still soft

- D5 ✓ and D8b ✓ for O1, O3 and K4 (D8b for K6) rest on simulated devices. Three of the four families' simulated
  devices had no manual behind them; I checked the three agents' ports by their tests and diffs, not line by line.
- The EtherCrab bus compiles against the staged start-up and never ran.
- F1, H3, H2, K5 and K6's ring type are scored from their descriptions.
- K5 is on the frontier through D6 alone, K6 through its unknown D9 alone.
- D8b names "terminals with startup SDO configuration"; no plain terminal in 0.0.5 has any (open question 11, yours
  to confirm).
- D12: the bias check counted most branch meetings in 0.0.5's gRPC handlers and `server/src/main.rs`, outside this
  seam (its count, not re-run). The proposal's single `Machine` service removes those for devices of an existing
  kind; a new kind is the kinds child.
- D7's gap ("Can't say yet") and the two child decisions without a log: kinds for a capability no kind covers, shared
  axis logic.
- The add-ons (K8, K9, K10, K16, H16, A1, A2, A3, P1, F4, K3 as a library) are undecided and independent of the seam.
- The Beckhoff scenario's facts come from one fact-finding pass, not cross-checked.
