//! The combined axes of a machine file: which of them the start refuses.

use ethercat_devices_axis::ecomodul::EcomodulFactory;
use ethercat_machine_file::{Families, Machine};
use ethercat_server::add_combined_axes;

const LIGHTS: &str = include_str!("../../ethercat-devices-axis/tests/machines/lights.toml");

/// What the start says of two lights, the second in this unit, with these tables.
fn problems(unit_of_the_second: &str, tables: &str) -> String {
    let mut file: toml::Table = LIGHTS.parse().unwrap();
    for (light, unit) in [("Light1", "um"), ("Light2", unit_of_the_second)] {
        let scale: toml::Table = format!("unit = \"{unit}\"\ndevice = 1").parse().unwrap();
        let signal = file["signal"][light].as_table_mut().unwrap();
        signal.insert("scale".into(), scale.into());
        let homing = "switch_speed = 40000\nmethod.limit_switch = { at = \"positive\", at_index_pulse = false }\n\
                      zero_speed = 800\nacceleration = 400000";
        signal.insert("homing".into(), homing.parse::<toml::Table>().unwrap().into());
        let limits = "position = { min = 0, max = 600000 }\nspeed.max = 40000\nacceleration.max = 400000";
        signal.insert("limits".into(), limits.parse::<toml::Table>().unwrap().into());
    }
    let file = Machine::parse(&format!("{file}\n{tables}")).unwrap();
    let mut config = file.config(&Families::new().family(EcomodulFactory));
    add_combined_axes(&file, &mut config, &mut Vec::new());
    ethercat_realtime::check(config).err().map(|error| error.to_string()).unwrap_or_default()
}

#[test]
fn the_start_refuses_a_combined_axis_that_clients_could_not_use_naming_what_is_wrong() {
    let lift = "[combined_axis.Lift]\naxes = { Light1 = 0, Light2 = 2000 }\n";
    assert_eq!(problems("um", lift), "");
    for (unit, tables, named) in [
        ("mm", lift, "Lift"),
        ("um", "[combined_axis.Lift]\naxes = { Light1 = 0 }", "Lift"),
        ("um", "[combined_axis.Lift]\naxes = { Light1 = 0, Light3 = 0 }", "Light3"),
        ("um", "[combined_axis.Light1]\naxes = { Light1 = 0, Light2 = 0 }", "Light1"),
        ("um", &format!("{lift}[combined_axis.Again]\naxes = {{ Light2 = 0, Light1 = 0 }}"), "Again"),
    ] {
        let told = problems(unit, tables);
        assert!(told.contains(named), "{tables}: {told:?}");
    }
}
