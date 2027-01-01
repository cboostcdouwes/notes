//! The smallest abstraction, to copy from: the two valves of `complete-example.toml`'s stamp as one
//! level named `Stamp`, on for down. Apart from the abstraction this is the stock server's `main`.
//!
//! `cargo run -p ethercat-stock-server --features simulated-ring --example stamp_as_one_target --
//! crates/ethercat-stock-server/complete-example.toml --sim`
//!
//! An abstraction of two axes, with parts, limits and numbers from the machine file's
//! `[abstraction]` tables, is `crates/polymx-machine/src/light_lift.rs`.

use ethercat_frontend::targets::FrontTarget;
use ethercat_machine_file::{FunctionBlockTypes, Machine};
use ethercat_port::{Description, Reading, Reason, TargetId, TargetInfo, TargetKind, Value};
use ethercat_realtime::Config;
use ethercat_server::{Arguments, ExtraServices, Parser, SimulatedRing, run};
use std::error::Error;

#[path = "../src/families.rs"]
mod families;
use families::families;

struct Stamp {
    up: TargetId,
    down: TargetId,
}

impl Stamp {
    /// A name the machine does not have is a problem the start reports.
    fn of(config: &mut Config) -> Stamp {
        Stamp { up: config.target("StampUp"), down: config.target("StampDown") }
    }
}

impl FrontTarget for Stamp {
    fn info(&self, _: &Description) -> TargetInfo {
        TargetInfo { writable: true, ..TargetInfo::new("Stamp", TargetKind::Boolean) }
    }

    fn made_of(&self) -> Vec<TargetId> {
        vec![self.up, self.down]
    }

    fn display_group(&self) -> Option<String> {
        Some("Stamp".into())
    }

    /// The valve that lets go comes first: the machine refuses to have both on.
    fn commands(&self, value: Value, _: &[Reading], _: &Description) -> Result<Vec<(TargetId, Value)>, Reason> {
        let (off, on) = match value {
            Value::Boolean(true) => (self.up, self.down),
            Value::Boolean(false) => (self.down, self.up),
            _ => return Err(Reason::WrongValueKind),
        };
        Ok(vec![(off, Value::Boolean(false)), (on, Value::Boolean(true))])
    }

    fn reading(&self, readings: &[Reading]) -> Reading {
        readings[usize::from(self.down)]
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let arguments = Arguments::parse();
    let file = Machine::load(&arguments.machine)?;
    let families = families();
    let mut config = file.config(&families);
    file.function_blocks(&mut config, &FunctionBlockTypes::every_machines());
    // Once the configuration has all its targets.
    let abstractions: Vec<Box<dyn FrontTarget>> = vec![Box::new(Stamp::of(&mut config))];
    let simulated = SimulatedRing::of_the_file(&families);
    Ok(run(config, &file, &arguments, abstractions, |_| ExtraServices::default(), simulated)?)
}
