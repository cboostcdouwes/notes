//! The server of a machine whose file says all there is to say of it. A machine with function
//! blocks, abstractions or gRPC services of its own has a `main` of its own, with those steps
//! added.

#![forbid(unsafe_code)]

use ethercat_devices_axis::ecomodul::EcomodulFactory;
use ethercat_devices_axis::ix7nh::Ix7nhFactory;
use ethercat_devices_beckhoff::{Ek1960Factory, El6224Factory, Terminals};
use ethercat_devices_iolink::ILR1040;
use ethercat_machine_file::{Families, FunctionBlockTypes, Machine};
use ethercat_server::{Arguments, ExtraServices, Parser, SimulatedRing, run};
use std::error::Error;

/// Every device model there is a driver for.
fn families() -> Families {
    Families::new()
        .family(Terminals)
        .family(Ek1960Factory)
        .family(El6224Factory::new().with_sensor(ILR1040))
        .family(EcomodulFactory)
        .family(Ix7nhFactory)
}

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
