# Problems of 0.0.5 that the split design fixes

Kept on the user's request of 2026-12-23, to show what the redesign is worth. One row per problem, grouped by
whether it was known before the redesign started. Each row names where the problem and its fix are recorded;
the details are there. "Fixed" means: in the design and the trial (`split-architecture.draft/`), not on the machine.

Started on 2026-12-23 from the notes; earlier findings may be missing. Add a row when the design or the trial
fixes something 0.0.5 has.

## Known before the redesign

These are the reasons the redesign was started.

| Problem in 0.0.5 | In the split design | Recorded in |
|---|---|---|
| A gRPC handler that holds a driver's lock delays the cycle thread | The cycle thread owns the drivers and takes no lock; clients reach it only through the port | `server-architecture.md` §1, §2 |
| Machine logic that must react within a cycle has no place: a client is too slow, and a rule in the server would be one more party to the drivers' locks | Function blocks run in the cycle | `server-architecture.md` §2, §9; `decisions.md` 2026-11-03 |
| A test without hardware runs the `Simulated` driver, not the real drivers | The real drivers run against simulated devices | `server-architecture.md` §2, §17 |
| PolyMX knowledge is spread through the server, so another machine cannot reuse it | A generic server, and one crate per machine | `server-architecture.md` §1, §8 |
| The server listens on a TCP address only; a test needs a real port | Not fixed yet: a test of the front end holds a client handle and needs no port; what the gRPC transport listens on is decided with it | `old/ethercat-server-split-architecture-proposal.md`, *Context*; `frontend.md` |
| Adding a device model means editing code every machine's cycle runs through | A device family is a crate behind the device interface | `device-support-growth.md`; `server-architecture.md` §13 |

## Found during the redesign

Not known when it started; found while the drivers were carried over and compared.

| Problem in 0.0.5 | In the split design | Recorded in |
|---|---|---|
| A failed homing of the sled is not reported: the drive's homing error is not read, and the axis stays "Homing" until a stop. A likely cause of the debug panel hanging on a sled homing; not confirmed on the rig | The condition `homing_failed` on every axis | `device-support-growth.rounds.md`, 2026-12-22 |
| A drive that never answers a homing, a plain move or an enable leaves the axis waiting without end; only a speed change of the sled had a deadline | Every command has a deadline; the axis gives it up with `command_not_taken` | `device-support-growth.rounds.md`, 2026-12-22 and 2026-12-23; `server-architecture.md` §14 |
| The two drives answer the same situation differently: a hold on the sled needs a reference, a fault reset during the fault reaction is dropped on the light lift, a fault with code 0 reads as a fault code, what a command is refused with | One set of commands, refusals and conditions for every axis, in code both drivers share | `server-architecture.md` §14; `device-support-growth.rounds.md`, 2026-12-22 |
| A move faster than the axis's highest speed or acceleration is silently made slower | It is rejected as out of range | `server-architecture.md` §5 |
| A travel whose upper limit is not above its lower is accepted | The start refuses it | `device-support-growth.rounds.md`, 2026-12-22 |
| The sled's power stage comes on by itself after the start and after a fault reset | It waits for `Enable` | `server-architecture.md` §14 |
| A changed encoder output setting of the sled drive is saved and only logged as needing a power cycle; the server runs on, and the laser scanner wired to that output gets the old pulse count | The driver tells the drive to restart itself and stops the start; the next start finds the value in place. The restart is from the manual, not yet tried on the drive | `device-support-growth.rounds.md`, 2026-12-23; 0.0.5: `server/lib/src/drivers/ix7nh.rs`, the "DRIVE POWER CYCLE REQUIRED" warning |
| A write takes effect whenever its handler runs: it changes the driver's commanded image at any moment of the cycle (`server/lib/src/drivers/el2008.rs`, the atomic `levels`), so which exchange carries it is not fixed, and two writes of one client can land in different cycles. Group to confirm: you named it on 2026-12-24 | A cycle takes every queued command at one step of the period; commands given together are taken by one cycle together; each outcome names its period | `server-architecture.md` §4, §5 (the port's queues) |
| A move with speed changes is a command of its own inside the sled's driver, which keeps the list of changes because the drive has no queue for them; only the sled has it | A function block, `move_profile`, on two settings every axis has; a driver's one rule is that a move during a move replaces it | `server-architecture.md` §14; `speed-settings.spike/RESULTS.md` |
| A write is answered before the cycle has acted on it, so "ok" says nothing about the device | The answer is the command's outcome: applied means the device received it | `server-architecture.md` §4 |

Checked in 0.0.5's code on 2026-12-23 (`server/lib/src/drivers/ix7nh.rs`): the hold that needs a reference, the
missing read of the homing error, the deadline for speed changes only, the encoder output's warning. The other rows of this table rest on the
records named, and were not looked up again in 0.0.5.
