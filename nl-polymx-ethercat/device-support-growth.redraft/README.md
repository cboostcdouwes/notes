# Redraft of the spike (2026-12-14)

The spike of `../device-support-growth.spike/` with four changes to the interface (add-ons A4, U1,
U2, S1 and S2 of `../device-support-growth.md`); what ran and what it showed is in that log, section
*The redraft*. Simulated ring only; nothing here runs on the rig.

## Build and test

    export CARGO_TARGET_DIR=<a directory outside the notes>
    cargo test --offline --workspace --no-default-features
    cargo build --offline --workspace        # EtherCrab bus: compiles, never run

## Where to read

- `crates/ethercat-realtime/src/bind.rs`: the binder and the list of parts.
- `crates/ethercat-realtime/src/device.rs`, `rules.rs`: what a device and a rule are called with.
- `crates/ethercat-port/src/types.rs`: `Event::Changed`, `Value::changed`, `TargetKind::Condition`.
- `porting/brief.md` and `porting/report-*.md`: what the three porting agents were given and returned.
