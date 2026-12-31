//! Sensors that follow the IO-Link Smart Sensor Profile on an EL6224 on a simulated ring,
//! through the cycle: their units, several channels, the output process data a control signal
//! needs. What the ports read is in `el6224_ports.rs`.

use ethercat_devices_beckhoff::{El6224Factory, SimEl6224, SimTerminal, Terminals};
use ethercat_devices_iolink::SimIoLinkSensor;
use ethercat_devices_iolink::smart_sensor::{
    Input, Measured, MeasurementUnit, Output, ProfileSensor, SimProfileSensor,
};
use ethercat_machine_file::Families;
use ethercat_port::Value;
use ethercat_realtime::Config;
use ethercat_testkit::{Rig, ring};

const PROFILED: &str = include_str!("machines/profiled.toml");
const MASTER: u16 = 1;

/// A measurement with two switching signals and the uncertainty flag, and one control signal.
const SENSOR: ProfileSensor = ProfileSensor {
    model: "PROFILED",
    vendor_id: 9,
    device_id: 77,
    version: 0x11,
    min_cycle_time: 20,
    input: Input::Pdi32Msdc32_1,
    output: Some(Output::Pdo8Bool1),
    uncertainty: true,
    units: &[MeasurementUnit { name: "mm", power_from_device_unit: 0 }],
    sent_scale: 0,
    own_numbers: &[],
};

fn families(sensor: ProfileSensor) -> Families {
    Families::new().family(Terminals).family(El6224Factory::new().with_sensor(sensor))
}

fn config(machine: &str, sensor: ProfileSensor) -> Config {
    ethercat_machine_file::config(machine, &families(sensor)).expect("the machine file loads")
}

/// The machine file's ring: the coupler, then a master with this sensor in its first two ports.
fn ring_of(sensor: &ProfileSensor) -> Vec<Box<dyn ethercat_realtime::SimDevice>> {
    let sensors = (0..2).map(|_| Box::new(SimProfileSensor::new(sensor)) as Box<dyn SimIoLinkSensor>).collect();
    ring![SimTerminal::new("EK1100"), SimEl6224::new(sensors)]
}

fn started() -> Rig {
    let mut rig = Rig::new(config(PROFILED, SENSOR), ring_of(&SENSOR));
    rig.step();
    rig
}

fn sensor<R>(rig: &Rig, port: usize, f: impl FnOnce(&mut SimProfileSensor) -> R) -> R {
    rig.sim.with_device::<SimEl6224, _>(MASTER, |master| f(master.sensor::<SimProfileSensor>(port)))
}

fn level(rig: &Rig, name: &str) -> Option<f64> {
    match rig.reading(name).value {
        Value::Float(measurement) => measurement,
        other => panic!("{name} reads {other:?}"),
    }
}

/// The values written to an object of the master during the start.
fn written(rig: &Rig, index: u16, sub: u8) -> Vec<Vec<u8>> {
    rig.sim
        .sdo_writes()
        .into_iter()
        .filter(|w| (w.0, w.1, w.2, w.4) == (MASTER, index, sub, true))
        .map(|w| w.3)
        .collect()
}

// -- readings --

#[test]
fn a_measurements_unit_is_the_one_stated_for_the_sensor() {
    let rig = started();
    let description = &rig.port.description;
    let target = description.target("LevelA").unwrap();
    assert_eq!(description.targets[usize::from(target)].unit.as_deref(), Some(SENSOR.units[0].name));
}

#[test]
fn a_sensor_with_several_channels_reads_each_channel_on_a_target_of_its_own() {
    let wide = ProfileSensor { input: Input::Pdi144Msdc48_3, output: None, uncertainty: false, ..SENSOR };
    let (devices, _) = PROFILED.split_once("[signal.").unwrap();
    let machine = format!("{devices}[signal.Wide]\ndevice = 1\nport = 1\n");
    let mut rig = Rig::new(config(&machine, wide), ring_of(&wide));
    sensor(&rig, 1, |sensor| {
        sensor.channels[0].measured = Measured::Value(100_000.0);
        sensor.channels[2].measured = Measured::Value(-300_000.0);
        sensor.channels[2].switching = [false, true];
    });
    rig.step();
    assert_eq!(level(&rig, "Wide"), Some(100_000.0));
    assert_eq!(level(&rig, "Wide.MDC3"), Some(-300_000.0));
    assert_eq!(rig.reading("Wide.SSC3.2").value, Value::Boolean(true));
}

// -- control signals --

#[test]
fn a_sensor_with_a_control_signal_gets_an_output_pdo_per_port_and_one_without_gets_none() {
    let rig = started();
    assert_eq!(written(&rig, 0x1C12, 0x00).last(), Some(&vec![2]));
    assert_eq!(written(&rig, 0x1C12, 0x02), [0x1601u16.to_le_bytes().to_vec()]);

    let reading_only = ProfileSensor { output: None, ..SENSOR };
    let mut rig = Rig::new(config(PROFILED, reading_only), ring_of(&reading_only));
    rig.step();
    assert!(written(&rig, 0x1C12, 0x00).is_empty());
    assert!(written(&rig, 0x1600, 0x00).is_empty());
}

#[test]
fn another_device_in_the_masters_place_is_a_mismatch_of_the_ring() {
    let ring = ring![SimTerminal::new("EK1100"), SimTerminal::new("EL2008")];
    let rig = Rig::new(config(PROFILED, SENSOR), ring);
    let mismatches = &rig.port.description.ring_mismatches;
    assert!(mismatches.iter().any(|mismatch| mismatch.starts_with("position 1")), "{mismatches:?}");
}
