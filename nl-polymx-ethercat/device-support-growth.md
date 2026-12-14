# Device support growth: what has to change when a machine needs a device the server doesn't know

## Problem

Confirmed by the user: 2026-12-14

Support for a device model is added to the server without editing the code that every machine's period runs
through. A machine that already runs is then not put at risk, and costs nothing, when another device is added. Changes
to that shared code get rarer as device support grows; no moment is declared at which it is frozen. Work on
different devices can go on at the same time. This holds for the current machine's devices and, as far as it can be
known now, for future machines whose devices have capabilities nobody can name yet.

## Situation

What exists now:

- **Today's server (`nl-polymx-ethercat`, 0.0.5)** has one driver module per device model under
  `server/lib/src/drivers/`. Nine were added between 2026-04-21 and 2026-11-18 (`git log --diff-filter=A`): digital
  input, EL2008, ILR1040, iX7NH, EL4002, EL6224, simulated, ECOMODUL, EK1960. All live in the one repo.
- **The split proposal** (`ethercat-server-split-architecture-proposal.md`, status: proposed) puts drivers in the
  `ethercat-realtime` crate. Its known limit 11: "Closed driver set. Drivers are variants of one enum, so a machine
  can't bring a driver from its own repo (M4)". State: noted.
- **The prototype** (`~/Cboost/nl-cboost-ethercat-lib`, 2026-11-18, not a git repo, built by Claude, simplifications
  not yet reviewed by the user: `TODO.md`):
  - Device models are a closed enum `Model` with five terminals (`crates/ethercat-realtime/src/model.rs:8`); what a
    model offers is a closed enum `Capability` (`model.rs:17`); driver state is a closed enum `Driver`
    (`driver.rs:9`).
  - Code that names a model, capability, driver variant, target kind or value variant sits in `model.rs`,
    `driver.rs`, `cycle.rs`, `machine.rs`, `sim.rs`, `rules.rs` (realtime), `types.rs` (port), `service.rs` and
    `ledger.rs` (gRPC), and the proto (grep, 2026-12-14). A new model of an existing kind touches `model.rs` and
    the simulated terminal; a device with a new shape touches all of them.
  - It has no axis drive, no IO-Link, no EK1960, no startup SDO configuration by a driver and no rejoin
    (`README.md`, *Not in the prototype*). So the driver interface it has was never tried on the devices that are
    hardest for it.
  - Protection rules already come from outside the realtime crate: a machine crate implements `Rule` and registers
    it by kind (`rules.rs:12`, `RuleKinds::with`); `examples/demo-machine` does so.
  - Code called from the cycle runs on the cycle thread. A panic there ends the process (`runtime.rs:86`).
- **What clients can address is a closed list of kinds** in the port and the protocol (`TargetKind`, `Value`,
  `types.rs:46`), chosen by the user on 2026-11-11 (proposal open question 5; `capability-set-options.md`,
  option 2). With it, a machine could bring a driver "only for existing kinds" (`capability-set-options.md`,
  comparison table).

What is wrong with it (user, 2026-12-14): a change to shared code for a new device is a risk to other machines,
has a cost per change (which cost was not said), and is a code change in the cycle thread. "It would be nice to
have an ethernet core that is 'done' at some point, for stability." No incident was named; the proposal's limit 11
names M4 (the parts move to separate repos later).

Time horizons (user, 2026-12-14): it is for the current machine, and for future machines with unknown
capabilities. No date. There is no fixed point at which the core is declared done ("No fixed point").

Who writes device support (user, 2026-12-14): "Probably only me (or the people that own ethercat), but work on
different devices may be in parallel (as has happened in polymx)."

What the user values beyond the stated need: stability of the shared core (user, 2026-12-14).

What it is part of: the split architecture proposal and the generic/PolyMX split (`generic-polymx-split.md`, M1,
M4). Whether anything waits on it: **assumed** nothing; the prototype's review and the choice of the generic repo
are open in `TODO.md`.

What happens if nothing is done: **assumed**: every new device model is a change in the generic crate, and a
machine repo that needs one waits for a generic release.

## Related decisions

- Parent: `ethercat-server-split-architecture-proposal.md` (proposed). This log covers its known limit 11.
- `capability-set-options.md`: kinds axis decided closed, 2026-11-11. Not taken as settled here: an answer in this
  research may reopen it, and then it is said so.
- `generic-polymx-split.md`: M1 to M5 decided 2026-11-03 (also in `decisions.md`).

## Requirements

Carried over from the notes with the status they have there, plus what the request adds. Only rows that can change
the choice.

| # | Requirement | Reason (what breaks without it) | Source | Priority | Verified |
|---|---|---|---|---|---|
| D1 | Support for a device model is added without editing the code every machine's period runs through; changes to that code get rarer as device support grows | A change there is a risk to other machines, has a cost per change, and is a change in the cycle thread; a core that is "done" gives stability (user) | user, 2026-12-14, reworded from "a solid core that will not have to be changed beyond a certain point" | should ("it would be nice") | yes (2026-12-14) |
| D2 | The generic part is reusable for other machines and holds no PolyMX knowledge | Other machines are to reuse it | `generic-polymx-split.md` M1; `decisions.md` 2026-11-03 | must | yes (2026-11-03) |
| D3 | The parts (generic, a machine's own) can live in separate repos without restructuring | They will become separate repos | `generic-polymx-split.md` M4; `decisions.md` 2026-11-03 | must | yes (2026-11-03) |
| D4 | Protection rules react within one period and keep acting when the exchange fails | The guards need cycle-time reaction | proposal R5 / M2 | must | yes (2026-11-09) |
| D5 | The stack runs in full without hardware, and the real driver code is what runs under simulation | The driver code is to be tested without the rig | proposal R9 | must | yes (2026-11-11) |
| D6 | A mistake in one device's code (an allocation, a blocking call, a long loop, a panic) can't delay or stop the period for the rest of the machine | Such a mistake on the cycle thread affects every device | user, 2026-12-14: "Prevented would be nice if there is a cheap way, but tests and reviews are absolutely fine" | could, and only at low cost | yes (2026-12-14) |
| D7 | Client code for two devices of the same kind is the same, and a wrong command or value type is caught before run time | The 2026-12-03 tests: with per-driver names a model-written client failed at run time on the second axis | `capability-set-options.md` (kinds closed, user, 2026-11-11) | as decided: closed kinds | no. Whether a capability no kind covers may change the port, protocol and client: "Can't say yet" (user, 2026-12-14). Known gap: options are compared for both cases |
| D8 | Every device of the current machine is supported without a special case for it in the shared code: two kinds of axis drive (one with several axes per device), a safety PLC whose layout is read from the device at startup, an IO-Link master with sensors behind its ports, terminals with startup SDO configuration | PolyMX is the first machine on the generic part (D2); a special case is shared code changed for one device (D1) | user, 2026-12-14: "All of them" | must | yes (2026-12-14) |
| D9 | A fact about a device model is stated in one place | A second copy drifts | user's standing instruction (one source per fact) | should | no |
| D10 | Linux in deployment; the server also builds and runs on Windows for testing | | proposal Q3 (user, 2026-11-11) | requested | no |
| D12 | Work on two different devices at the same time doesn't meet in the same code | In PolyMX devices were worked on in parallel and "it caused real trouble": branches met in the same code (user) | user, 2026-12-14 | should, weighs as much as D1 | yes (2026-12-14) |
| D13 | The shared core is extremely small | Not stated. *Inferred:* the less code every machine runs through, the less there is to keep stable (D1) | user, 2026-12-14: "try to keep the shared core extremely small" | should (as worded) | no |
| D11 | Runtime-loadable drivers | No machine needs them | `generic-polymx-split.md` W1 (assumption) | won't | no |

## Options

| # | Summary | Fits | Costs | Reversibility | Verdict |
|---|---|---|---|---|---|
| O1 | **The user's proposal (2026-12-14):** a core that stops changing beyond a certain point, built like a microkernel, with extension points for drivers and guards | | | | not judged yet |

## Open questions

1. D13: what does an extremely small core protect, and what counts as inside it? Decides how far code is moved
   out of the shared part when that costs something elsewhere.
2. Known gap (D7): whether a capability no existing kind covers may change the port, the protocol and the client
   library. The user can't say yet (2026-12-14).
3. D9 and D10 are unverified; neither decides yet.

Answered on 2026-12-14: the problem (confirmed); what goes wrong when shared code changes (D1's reason); which
machines (current and future, unknown capabilities); who writes device support (the owners of the EtherCAT code);
isolation (D6: could); no fixed freeze point; parallel work (D12: should, as heavy as D1); the current machine's
devices (D8: must, all of them).
