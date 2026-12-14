# Device support growth: frontier at a glance

2026-12-14, after round 2. Nothing chosen. Tables and records are in `device-support-growth.md` (the log); this page
only says where to look and what the choice turns on.

## Where things are

| What | Where |
|---|---|
| Requirements D1 to D15 with your answers | log, *Requirements* |
| Scores per design, and the scoring rules | log, *Matrix* |
| Frontier verdicts and what each design trades | log, *The frontier and the records (round 2)* |
| Harms and reversibility per frontier design | log, *Harms ...*, *Reversibility* |
| First draft (O1's interface), run | `device-support-growth.draft/src/core_seam.rs`, `src/devices/`, `tests/run.rs` |
| Second draft (F3, bytes and call order), run | `device-support-growth.draft/src/blind_core.rs`, `src/parts.rs`, `tests/blind.rs` |
| All-Beckhoff scenario | `beckhoff-catalogue-coverage.md` |
| The same content for colleagues, for a wider group | `device-support-growth.overview-ethercat.md`, `device-support-growth.overview-wide.md` |

## What the choice turns on

Eight designs are on the frontier, in six positions. Each line is one way to weigh your shoulds:

| If you weigh | You get | And give up |
|---|---|---|
| D1 and D12 with the contract kept in the core | O3 (your leaning: all drivers in the generic repo), O1 once a machine repo must bring its own | D13 stays "about as large as now"; D9, D12 partly |
| The same, with the ring fixed at build time | K6: no registry, a ring the compiler checks | A rebuild per ring change, a binary per machine. Not drafted, not checked |
| Least work, and D5 as it runs today | O2, with the pin (F14) and the kit (K8) as add-ons | D1, D12, D13 |
| D9 by making a model a file | F1 or H3 (same cells) | D1, D12 partly, D13: the core is edited per non-mapping class. Not run |
| D6 for all device code | H2 | D13; D6 is your "could, only if cheap". Not run |
| D6 for part of the device code | K5 | D13. Not run |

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

## What is still soft

- No design has D8b ✓. O1, O3 and F3 ran as skeleton devices on a fake ring. Porting one real drive onto the
  interface would settle it for O1 and O3; it is the one costly step this research proposes. Not started, needs your
  go-ahead.
- F1, H3, H2, K5 and K6 are scored from their descriptions. K6's return was not put to an independent check.
- O2 is on the frontier through D5 alone, K5 through D6 alone.
- D12: the bias check counted most branch meetings in 0.0.5's gRPC handlers and `server/src/main.rs`, outside this
  seam (its count, not re-run). The proposal's single `Machine` service removes those for devices of an existing
  kind; a new kind is the kinds child.
- D7's gap ("Can't say yet") and the two child decisions without a log: kinds for a capability no kind covers, shared
  axis logic.
- The add-ons (K8, K9, K10, K16, H16, A1, P1, F4, K3 as a library) are undecided and independent of the seam.
- The Beckhoff scenario's facts come from one fact-finding pass, not cross-checked.
