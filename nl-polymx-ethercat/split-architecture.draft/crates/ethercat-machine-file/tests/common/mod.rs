#![allow(dead_code)]

use ethercat_devices_beckhoff::{SimTerminal, Terminals};
use ethercat_machine_file::{Families, Machine};
use ethercat_realtime::{Config, SimDevice, functions};
pub use ethercat_testkit::Rig;

pub const CLAMP: &str = include_str!("../machines/clamp.toml");

pub fn families() -> Families {
    Families::new().family(Terminals)
}

/// The devices and signals of a machine file, with no function block.
pub fn devices(machine: &str) -> Config {
    ethercat_machine_file::config(machine, &families()).unwrap()
}

/// The clamp's interlock.
pub const CLAMP_VALVES: &str = "ClampValves";
/// The clamp's client-held guard.
pub const KEEP_CLOSED: &str = "KeepClosed";

/// The clamp with its function blocks.
pub fn clamp() -> Config {
    let mut config = devices(CLAMP);
    functions::utility::mutually_exclusive(&mut config, CLAMP_VALVES, &["Close", "Open"]);
    functions::utility::held_guard(&mut config, KEEP_CLOSED, &[("Close", true), ("Closed", true)], &["Close", "Open"]);
    config
}

/// The clamp's file with `stated` stated as well, or in place of what the file has there.
pub fn clamp_stating(stated: &str) -> String {
    fn state(table: &mut toml::Table, stated: toml::Table) {
        for (key, value) in stated {
            match (table.get_mut(&key), value) {
                (Some(toml::Value::Table(table)), toml::Value::Table(stated)) => state(table, stated),
                (_, value) => drop(table.insert(key, value)),
            }
        }
    }
    let mut file: toml::Table = CLAMP.parse().unwrap();
    state(&mut file, stated.parse().expect("a row states TOML"));
    file.to_string()
}

/// The clamp's file without its coupler, so ring position 0 is declared by nothing.
pub fn clamp_without_its_coupler() -> String {
    let coupler = "[[device]]\nposition = 0\nmodel = \"EK1100\"\n";
    assert!(CLAMP.contains(coupler));
    CLAMP.replace(coupler, "")
}

/// The clamp's ring, simulated.
pub fn clamp_ring() -> Vec<Box<dyn SimDevice>> {
    families().simulated_ring(&Machine::parse(CLAMP).unwrap()).unwrap()
}

/// Each of `named` holds the words that one of the problems names, and there is no other one.
pub fn assert_each_is_named(problems: &[String], named: &[&str]) {
    assert_eq!(problems.len(), named.len(), "{problems:#?}");
    for words in named {
        let names_them = |problem: &&String| words.split(' ').all(|word| problem.contains(word));
        assert!(problems.iter().any(|problem| names_them(&problem)), "{words}: {problems:#?}");
    }
}

pub const EL2008: u16 = 2;
pub const EL4002: u16 = 3;

/// A configuration of the clamp's devices on the clamp's ring.
pub fn started(config: Config) -> Rig {
    Rig::new(config, clamp_ring())
}

/// Sets what the field wiring presents to an input channel of a simulated terminal.
pub fn set_input(rig: &Rig, position: u16, channel: u8, level: bool) {
    rig.sim.with_device::<SimTerminal, _>(position, |terminal| terminal.set_input(channel, level));
}
