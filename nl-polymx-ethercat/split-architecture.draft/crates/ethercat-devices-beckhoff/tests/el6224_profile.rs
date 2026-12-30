//! Sensors that follow the IO-Link Smart Sensor Profile on an EL6224 on a simulated ring,
//! through the cycle: several signals per port, a control signal a port's sensor takes, ports
//! dropping out of operation.

use ethercat_devices_beckhoff::{El6224Factory, SimEl6224, SimTerminal, Terminals};
use ethercat_devices_iolink::smart_sensor::{
    Input, Measured, MeasurementUnit, Output, ProfileSensor, SimProfileSensor,
};
use ethercat_devices_iolink::SimIoLinkSensor;
use ethercat_machine_file::Families;
use ethercat_port::Value;
use ethercat_realtime::Config;
use ethercat_testkit::{CountingAllocator, Rig, ring};

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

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
};

fn families(sensor: ProfileSensor) -> Families {
    Families::new()
        .family(Terminals)
        .family(El6224Factory::new().with_sensor(sensor))
}

fn config(machine: &str, sensor: ProfileSensor) -> Config {
    ethercat_machine_file::config(machine, &families(sensor)).expect("the machine file loads")
}

/// The machine file's ring: the coupler, then a master with this sensor in its first two ports.
fn ring_of(sensor: &ProfileSensor) -> Vec<Box<dyn ethercat_realtime::SimDevice>> {
    let sensors = (0..2)
        .map(|_| Box::new(SimProfileSensor::new(sensor)) as Box<dyn SimIoLinkSensor>)
        .collect();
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

fn measure(rig: &Rig, port: usize, measured: Measured) {
    sensor(rig, port, |sensor| sensor.channels[0].measured = measured);
}

fn level(rig: &Rig, name: &str) -> Option<f64> {
    match rig.reading(name).value {
        Value::Number(measurement) => measurement,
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
fn each_of_a_sensors_signals_reads_on_a_target_of_its_own() {
    let mut rig = started();
    sensor(&rig, 0, |sensor| {
        sensor.channels[0].measured = Measured::Value(-1234.0);
        sensor.channels[0].switching = [true, false];
        sensor.channels[0].uncertain = true;
    });
    measure(&rig, 1, Measured::Value(77.0));
    rig.step();
    assert_eq!(level(&rig, "LevelA"), Some(-1234.0));
    assert_eq!(rig.reading("LevelA.SSC.1").value, Value::Digital(true));
    assert_eq!(rig.reading("LevelA.Uncertainty").value, Value::Digital(true));
    assert_eq!(level(&rig, "LevelB"), Some(77.0));

    sensor(&rig, 0, |sensor| {
        sensor.channels[0].switching = [false, true];
        sensor.channels[0].uncertain = false;
    });
    rig.step();
    assert_eq!(rig.reading("LevelA.SSC.1").value, Value::Digital(false));
    assert_eq!(rig.reading("LevelA.Uncertainty").value, Value::Digital(false));
}

#[test]
fn a_measurements_unit_is_the_one_stated_for_the_sensor() {
    let rig = started();
    let description = &rig.port.description;
    let target = description.target("LevelA").unwrap();
    assert_eq!(description.targets[usize::from(target)].unit.as_deref(), Some(SENSOR.units[0].name));
}

#[test]
fn a_substitute_value_reads_as_no_measurement_on_a_port_that_stays_in_operation() {
    let mut rig = started();
    for measured in [Measured::BelowRange, Measured::AboveRange, Measured::Nothing] {
        measure(&rig, 0, measured);
        rig.step();
        assert_eq!(level(&rig, "LevelA"), None, "{measured:?}");
    }
    assert_eq!(rig.edges("LevelA.out_of_operation"), (0, 0));
    measure(&rig, 0, Measured::Value(5.0));
    rig.step();
    assert_eq!(level(&rig, "LevelA"), Some(5.0));
}

#[test]
fn a_measurement_outside_the_sensors_range_is_a_condition_of_the_sensor_for_its_side() {
    let mut rig = started();
    let raised = |rig: &Rig| ["below_range", "above_range"].map(|side| {
        rig.reading(&format!("LevelA.{side}")).value == Value::Digital(true)
    });
    for (measured, sides) in [
        (Measured::BelowRange, [true, false]),
        (Measured::AboveRange, [false, true]),
        (Measured::Nothing, [false, false]),
        (Measured::Value(5.0), [false, false]),
    ] {
        measure(&rig, 0, measured);
        rig.step();
        assert_eq!(raised(&rig), sides, "{measured:?}");
    }
    // Described as the port's own condition is.
    let description = &rig.port.description;
    let described = |name: &str| {
        let target = &description.targets[usize::from(description.target(name).unwrap())];
        (target.kind, target.origin, target.device, target.part_of)
    };
    assert_eq!(described("LevelA.below_range"), described("LevelA.out_of_operation"));
}

#[test]
fn a_port_out_of_operation_clears_the_conditions_of_the_sensors_range() {
    let mut rig = started();
    measure(&rig, 0, Measured::AboveRange);
    rig.step();
    assert_eq!(rig.reading("LevelA.above_range").value, Value::Digital(true));
    rig.sim.with_device::<SimEl6224, _>(MASTER, |master| master.unplug(0));
    rig.steps(2);
    assert_eq!(rig.reading("LevelA.above_range").value, Value::Digital(false));
    assert_eq!(rig.reading("LevelA.out_of_operation").value, Value::Digital(true));
}

#[test]
fn a_sensor_with_several_channels_reads_each_channel_on_a_target_of_its_own() {
    let wide = ProfileSensor {
        input: Input::Pdi144Msdc48_3,
        output: None,
        uncertainty: false,
        ..SENSOR
    };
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
    assert_eq!(rig.reading("Wide.SSC3.2").value, Value::Digital(true));
}

// -- control signals --

#[test]
fn a_control_signal_reaches_the_sensor_of_its_own_port_only() {
    let mut rig = started();
    measure(&rig, 0, Measured::Value(10.0));
    measure(&rig, 1, Measured::Value(20.0));
    rig.command("LevelA.CSC", Value::Digital(true));
    rig.steps(2);
    assert!(sensor(&rig, 0, |sensor| sensor.disabled(0)));
    assert!(!sensor(&rig, 1, |sensor| sensor.disabled(0)));
    assert_eq!(rig.reading("LevelA.CSC").value, Value::Digital(true));
    assert_eq!(level(&rig, "LevelA"), None);
    assert_eq!(level(&rig, "LevelB"), Some(20.0));

    rig.command("LevelA.CSC", Value::Digital(false));
    rig.command("LevelB.CSC", Value::Digital(true));
    rig.steps(2);
    assert_eq!(level(&rig, "LevelA"), Some(10.0));
    assert_eq!(level(&rig, "LevelB"), None);
}

#[test]
fn a_sensor_with_a_control_signal_gets_an_output_pdo_per_port_and_one_without_gets_none() {
    let rig = started();
    assert_eq!(written(&rig, 0x1C12, 0x00).last(), Some(&vec![2]));
    assert_eq!(written(&rig, 0x1C12, 0x02), [0x1601u16.to_le_bytes().to_vec()]);

    let reading_only = ProfileSensor {
        output: None,
        ..SENSOR
    };
    let mut rig = Rig::new(config(PROFILED, reading_only), ring_of(&reading_only));
    rig.step();
    assert!(written(&rig, 0x1C12, 0x00).is_empty());
    assert!(written(&rig, 0x1600, 0x00).is_empty());
}

// -- a port out of operation --

#[test]
fn a_port_out_of_operation_reads_no_measurement_and_its_levels_go_stale() {
    let mut rig = started();
    sensor(&rig, 0, |sensor| sensor.channels[0].switching = [true, false]);
    rig.step();
    let near = rig.reading("LevelA.SSC.1");
    rig.sim.with_device::<SimEl6224, _>(MASTER, |master| master.unplug(0));
    rig.steps(2);
    assert_eq!(level(&rig, "LevelA"), None);
    assert_eq!(rig.reading("LevelA.SSC.1").value, near.value);
    assert_eq!(rig.reading("LevelA.SSC.1").fresh_at, near.fresh_at);
    assert_eq!(rig.edges("LevelA.out_of_operation"), (1, 0));
    assert_eq!(rig.edges("LevelB.out_of_operation"), (0, 0));

    rig.sim.with_device::<SimEl6224, _>(MASTER, |master| master.plug(0));
    rig.step();
    assert!(rig.reading("LevelA.SSC.1").fresh_at > near.fresh_at);
    assert_eq!(rig.edges("LevelA.out_of_operation"), (1, 1));
}

#[test]
fn another_device_in_the_masters_place_is_a_mismatch_of_the_ring() {
    let ring = ring![SimTerminal::new("EK1100"), SimTerminal::new("EL2008")];
    let rig = Rig::new(config(PROFILED, SENSOR), ring);
    let mismatches = &rig.port.description.ring_mismatches;
    assert!(mismatches.iter().any(|mismatch| mismatch.starts_with("position 1")), "{mismatches:?}");
}

#[test]
fn a_control_signal_of_a_port_out_of_operation_goes_stale() {
    let mut rig = started();
    rig.sim.with_device::<SimEl6224, _>(MASTER, |master| master.unplug(0));
    rig.steps(2);
    let before = rig.reading("LevelA.CSC").fresh_at;
    rig.steps(5);
    assert_eq!(rig.reading("LevelA.CSC").fresh_at, before);
}

// -- invariant, not a behaviour: the device's period code doesn't allocate --

#[test]
fn periods_with_readings_commands_and_ports_dropping_out_dont_allocate() {
    let mut rig = started();
    let mut allocations = 0;
    for period in 0..300u32 {
        measure(&rig, (period % 2) as usize, Measured::Value(f64::from(period) - 150.0));
        match period % 50 {
            5 => drop(rig.send("LevelA.CSC", Value::Digital(true))),
            15 => drop(rig.send("LevelA.CSC", Value::Digital(false))),
            25 => rig.sim.with_device::<SimEl6224, _>(MASTER, |master| master.unplug(1)),
            35 => rig.sim.with_device::<SimEl6224, _>(MASTER, |master| master.plug(1)),
            _ => {}
        }
        allocations += rig.step_counting_allocations();
    }
    assert_eq!(allocations, 0);
}
