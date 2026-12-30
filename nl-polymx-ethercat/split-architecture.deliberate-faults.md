# Deliberate faults in the drivers, gRPC and the panel (2026-12-30)

One small fault at a time was put into the draft's code (state of 13:40), and every test was run against it.
A fault that no test finds shows code that you have to check by reading.

| Crate | Faults | Found | Missed |
|---|---:|---:|---:|
| EK1960, EL6224, terminals | 272 | 255 | 17 |
| IO-Link sensors | 173 | 172 | 1 |
| gRPC | 163 | 147 | 16 |
| Debug panel, its Rust | 159 | 128 | 31 |
| **Total** | **767** | **702 (92 %)** | **65** |

Another 123 faults did not compile and were left out. Not covered: the axis drivers, the simulated devices, and
`panel.js`, which has no tests at all.

## Worth a test

The code is right in all of these; a later mistake would go unnoticed. The first four tests are written, pass, and
find six of the 65: [patch](split-architecture.evidence/four-driver-tests.patch).

| Nothing tests that | Where | Urgency |
|---|---|---|
| **a standard output of the EK1960 can be switched off**, and that the others then stay on | `ek1960.rs:742` | before the machine |
| another device in the EK1960's place stops the machine | `ek1960.rs:429` | before the review |
| another device in the EL6224's place stops the machine | `el6224.rs:183` | before the review |
| a control signal of a sensor that is out of operation goes stale | `el6224.rs:400` | low |
| the EK1960 refuses a ring that grants it too few bytes | `ek1960.rs:686` | low |
| the answer names the right command when the third or a later one of a call is rejected | `ethercat-grpc/src/service.rs:97` | low |
| a stable client is not compatible with a pre-release server | `ethercat-grpc/src/version.rs:28` | before 1.0.0 |
| the panel starts toggling from the level the target has | `ethercat-debug-panel/src/pages.rs:153` | low |

The other missed faults change a log line, a sentence for the operator, a limit by one, or nothing at all.

## What it says about the review

- **IO-Link and terminals:** the tests carry them. Read the test names and the tables against the manuals.
- **EK1960 and EL6224:** read `apply`, `startup` and the ring check; the rest is well tested.
- **gRPC:** the conversion and the answers are well tested. Seven of its misses are one table that does nothing:
  `block_state` (`convert.rs:127`) translates numbers that are the same on both sides, so it can become a cast.
- **Panel:** its Rust is tested where it can do harm (what it passes on, which file and which page it accepts).
  The page itself is only checked by using it.

Kept for a rerun: `~/.cache/split-draft-ideas/`, `faults-mut` (built, one fault per number in `MUTANT`), `tests-tools/faults.json`.
