//! The server of a machine whose file says all there is to say of it. A machine with function
//! blocks, abstractions or gRPC services of its own has a `main` of its own, with those steps
//! added.

#![forbid(unsafe_code)]

mod families;

use ethercat_machine_file::{FunctionBlockTypes, Machine};
use ethercat_server::{Arguments, ExtraServices, Parser, SimulatedRing, run};
use families::families;
use std::error::Error;

fn main() -> Result<(), Box<dyn Error>> {
    let arguments = Arguments::parse();
    let file = Machine::load(&arguments.machine)?;
    let families = families();
    let mut config = file.config(&families);
    file.function_blocks(&mut config, &FunctionBlockTypes::every_machines());
    let simulated = SimulatedRing::of_the_file(&families);
    Ok(run(config, &file, &arguments, Vec::new(), |_| ExtraServices::default(), simulated)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ethercat_testkit::Rig;

    const COMPLETE: &str = include_str!("../complete-example.toml");

    /// The machine with one device more of each model that needs no table and is not in it.
    fn with_every_model() -> Machine {
        let mut text: toml::Table = COMPLETE.parse().unwrap();
        let devices = text["device"].as_array_mut().unwrap();
        let has = |devices: &[toml::Value], model: &str| devices.iter().any(|of| of["model"].as_str() == Some(model));
        for model in families().models() {
            if !has(devices, model) {
                let position = devices.len();
                let device: toml::Table = format!("position = {position}\nmodel = \"{model}\"").parse().unwrap();
                devices.push(device.into());
            }
        }
        Machine::parse(&text.to_string()).unwrap()
    }

    #[test]
    fn the_complete_example_has_every_type_of_function_block() {
        let machine = Machine::parse(COMPLETE).unwrap();
        for block_type in FunctionBlockTypes::every_machines().names() {
            assert!(machine.functions.iter().any(|block| block.block_type == block_type), "{block_type}");
        }
    }

    #[test]
    fn the_reference_has_every_key_the_complete_example_uses() {
        let reference = ethercat_machine_file::reference(&families(), &FunctionBlockTypes::every_machines());
        let file: toml::Table = COMPLETE.parse().unwrap();
        let named = ["signal", "function"].map(|tables| file[tables].as_table().unwrap().values());
        let tables = named.into_iter().flatten().chain(file["device"].as_array().unwrap());
        let its_own = file.keys().filter(|key| !["device", "signal", "function"].contains(&key.as_str()));
        for key in tables.flat_map(|table| table.as_table().unwrap().keys()).chain(its_own) {
            assert!(reference.contains(&format!("\n- `{key}`: ")), "{key}");
        }
    }

    /// With the ring turned by any number of positions, every device is at a position of each other model once.
    #[test]
    fn a_position_with_a_device_of_another_model_is_told_and_no_other() {
        let machine = with_every_model();
        let families = families();
        let count = machine.devices.len();
        for turned in 0..count {
            let mut ring = families.simulated_ring(&machine).unwrap();
            ring.rotate_left(turned);
            let model = |at: usize| &machine.devices[at % count].model;
            let another = (0..count).filter(|at| model(*at) != model(at + turned)).count();
            let rig = Rig::new(machine.config(&families), ring);
            let told = &rig.port.description.ring_mismatches;
            assert_eq!(told.len(), another, "turned by {turned}: {told:?}");
        }
    }
}
