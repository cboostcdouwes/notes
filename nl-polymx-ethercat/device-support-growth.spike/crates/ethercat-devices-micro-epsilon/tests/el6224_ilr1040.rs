//! ILR1040 sensors on an EL6224 on a simulated ring, through the cycle: readings per port, ports
//! dropping out of operation, quality decoding, refused machine files, refused start-up writes,
//! a failed exchange, and a sensor model defined here rather than in any crate.

use ethercat_devices_beckhoff::{
    El6224Factory, IoLinkSensor, PortSettings, SimEl6224, SimIoLinkSensor, Terminals,
};
use ethercat_devices_micro_epsilon::{Ilr1040, SimIlr1040};
use ethercat_port::{Measurement, Quality, Source, Value};
use ethercat_realtime::{Devices, RuleKinds, SimHandle, StartError};
use ethercat_testkit::{CountingAllocator, Rig};
use std::time::Duration;

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

const DISTANCE: &str = include_str!("machines/distance.toml");
const MASTER: u16 = 1;
/// The machine file's signals, by port.
const SIGNALS: [&str; 3] = ["DistanceA", "DistanceB", "DistanceC"];

fn devices() -> Devices {
    Devices::new()
        .with(Terminals)
        .with(El6224Factory::new().with_sensor(Ilr1040))
}

fn master<R>(rig: &Rig, f: impl FnOnce(&mut SimEl6224) -> R) -> R {
    rig.sim.with_device::<SimEl6224, _>(MASTER, f)
}

fn set_sensor(rig: &Rig, port: usize, distance: i32, status: u8) {
    master(rig, |master| {
        let sensor = master.sensor::<SimIlr1040>(port);
        sensor.distance = distance;
        sensor.status = status;
    });
}

fn started() -> Rig {
    let mut rig = Rig::new(DISTANCE, &devices(), &RuleKinds::builtin());
    rig.step();
    rig
}

fn measurement(rig: &Rig, name: &str) -> Option<Measurement> {
    match rig.reading(name).value {
        Value::Measurement(measurement) => measurement,
        other => panic!("{name} reads {other:?}"),
    }
}

/// The status byte of an ILR1040 reporting this quality in bits 2-3.
fn quality_bits(quality: u8) -> u8 {
    quality << 2
}

/// Starts `machine` and returns the error, with the simulated ring it would have run on.
fn refused(machine: &str, devices: &Devices) -> (StartError, SimHandle) {
    let mut handle = None;
    let error = Rig::prepared(machine, devices, &RuleKinds::builtin(), |sim| {
        handle = Some(sim.clone())
    })
    .err()
    .expect("the start fails");
    (error, handle.unwrap())
}

fn refused_before_the_bus(machine: &str) {
    let (error, sim) = refused(machine, &devices());
    assert!(matches!(error, StartError::Config(_)), "{error:?}");
    assert!(sim.sdo_writes().is_empty(), "the bus was touched");
}

// -- readings --

#[test]
fn each_populated_port_reads_its_own_sensors_distance_and_quality() {
    let mut rig = started();
    let qualities = [Quality::Acceptable, Quality::Good, Quality::Excellent];
    for (port, _) in SIGNALS.iter().enumerate() {
        set_sensor(&rig, port, 1000 + port as i32, quality_bits(port as u8 + 1));
    }
    rig.step();
    for (port, name) in SIGNALS.iter().enumerate() {
        assert_eq!(
            measurement(&rig, name),
            Some(Measurement {
                value: 1000 + port as i32,
                quality: qualities[port],
            }),
            "{name}"
        );
        assert_eq!(rig.reading(name).fresh_at, rig.state.as_ref().map(|s| s.period));
    }
}

#[test]
fn a_port_out_of_operation_reads_no_measurement_while_the_others_keep_reading_and_comes_back() {
    let mut rig = started();
    for port in 0..3 {
        set_sensor(&rig, port, 500, quality_bits(2));
    }
    master(&rig, |master| master.unplug(1));
    rig.step();
    assert_eq!(measurement(&rig, "DistanceB"), None);
    assert!(rig.reading("DistanceB").fresh_at.is_some(), "the exchange carried the port");
    set_sensor(&rig, 0, 501, quality_bits(2));
    rig.step();
    assert_eq!(measurement(&rig, "DistanceA").map(|m| m.value), Some(501));
    assert_eq!(measurement(&rig, "DistanceC").map(|m| m.value), Some(500));
    assert_eq!(rig.condition_edges(MASTER, "port_1_out_of_operation"), (1, 0));

    master(&rig, |master| master.plug(1));
    rig.step();
    assert_eq!(measurement(&rig, "DistanceB").map(|m| m.value), Some(500));
    assert_eq!(rig.condition_edges(MASTER, "port_1_out_of_operation"), (1, 1));
    assert_eq!(rig.condition_edges(MASTER, "port_0_out_of_operation"), (0, 0));
}

#[test]
fn every_quality_level_decodes() {
    let mut rig = started();
    let levels = [
        Quality::Insufficient,
        Quality::Acceptable,
        Quality::Good,
        Quality::Excellent,
    ];
    for (bits, quality) in levels.into_iter().enumerate() {
        set_sensor(&rig, 0, 1, quality_bits(bits as u8));
        rig.step();
        assert_eq!(measurement(&rig, "DistanceA").map(|m| m.quality), Some(quality));
    }
}

#[test]
fn a_status_byte_with_bit_5_set_still_decodes_its_quality() {
    // A mask spelled as decimal 11 instead of binary 11 also covers bit 5 and turns every
    // quality into unknown.
    let mut rig = started();
    for (bits, quality) in [(0, Quality::Insufficient), (3, Quality::Excellent)] {
        set_sensor(&rig, 0, 1, quality_bits(bits) | 1 << 5);
        rig.step();
        assert_eq!(measurement(&rig, "DistanceA").map(|m| m.quality), Some(quality));
    }
}

#[test]
fn a_negative_distance_reads_negative() {
    let mut rig = started();
    set_sensor(&rig, 2, -1234, quality_bits(3));
    rig.step();
    assert_eq!(measurement(&rig, "DistanceC").map(|m| m.value), Some(-1234));
}

#[test]
fn a_failed_exchange_leaves_the_readings_stale() {
    let mut rig = started();
    set_sensor(&rig, 0, 700, quality_bits(2));
    rig.step();
    let before = rig.reading("DistanceA");
    rig.sim.set_failing(true);
    set_sensor(&rig, 0, 800, quality_bits(0));
    rig.steps(3);
    assert_eq!(rig.reading("DistanceA").value, before.value);
    assert_eq!(rig.reading("DistanceA").fresh_at, before.fresh_at);
    rig.sim.set_failing(false);
    rig.step();
    assert_eq!(measurement(&rig, "DistanceA").map(|m| m.value), Some(800));
}

// -- start-up --

#[test]
fn each_populated_port_is_given_the_sensors_settings_and_the_others_none() {
    let rig = started();
    let settings = Ilr1040.settings();
    let written = |index: u16, sub: u8| {
        rig.sim
            .sdo_writes()
            .into_iter()
            .filter(|w| (w.0, w.1, w.2, w.4) == (MASTER, index, sub, true))
            .map(|w| w.3)
            .collect::<Vec<_>>()
    };
    for port in 0..3u16 {
        let block = 0x8000 + 0x10 * port;
        assert_eq!(written(block, 0x04), [settings.device_id.to_le_bytes().to_vec()]);
        assert_eq!(written(block, 0x05), [settings.vendor_id.to_le_bytes().to_vec()]);
        assert_eq!(written(block, 0x24), [vec![settings.pd_in_length]]);
        assert_eq!(written(block, 0x28), [settings.start.to_le_bytes().to_vec()]);
    }
    assert!(written(0x8030, 0x28).is_empty());
}

#[test]
fn a_master_without_sensors_writes_nothing_and_starts() {
    let machine = DISTANCE
        .replace("sensors = 3", "sensors = 0")
        .split("[signal.")
        .next()
        .unwrap()
        .to_owned();
    let mut rig = Rig::new(&machine, &devices(), &RuleKinds::builtin());
    rig.step();
    assert!(rig.sim.sdo_writes().is_empty());
    assert_eq!(rig.sim.exchanges(), 1);
}

#[test]
fn a_mapping_write_the_master_refuses_stops_the_start_naming_the_device() {
    let error = Rig::prepared(DISTANCE, &devices(), &RuleKinds::builtin(), |sim| {
        sim.with_device::<SimEl6224, _>(MASTER, |master| master.refuse_write(0x1C13, 0x03))
    })
    .err()
    .expect("the start fails");
    let StartError::Bus(message) = error else {
        panic!("expected a bus error, got {error:?}");
    };
    assert!(message.contains(&format!("position {MASTER}")), "{message}");
    assert!(message.contains("0x1C13:03"), "{message}");
}

#[test]
fn a_port_settings_write_the_master_refuses_stops_the_start_naming_the_device() {
    let error = Rig::prepared(DISTANCE, &devices(), &RuleKinds::builtin(), |sim| {
        sim.with_device::<SimEl6224, _>(MASTER, |master| master.refuse_write(0x8010, 0x24))
    })
    .err()
    .expect("the start fails");
    let StartError::Bus(message) = error else {
        panic!("expected a bus error, got {error:?}");
    };
    assert!(message.contains(&format!("position {MASTER}")), "{message}");
    assert!(message.contains("0x8010:24"), "{message}");
}

// -- machine file --

#[test]
fn more_sensors_than_the_master_has_ports_is_refused_before_the_bus_is_touched() {
    refused_before_the_bus(&DISTANCE.replace("sensors = 3", "sensors = 5"));
}

#[test]
fn a_signal_on_an_unpopulated_port_is_refused_before_the_bus_is_touched() {
    refused_before_the_bus(&DISTANCE.replace("port = 2", "port = 3"));
}

#[test]
fn two_signals_on_one_port_are_refused_before_the_bus_is_touched() {
    refused_before_the_bus(&DISTANCE.replace("port = 2", "port = 1"));
}

#[test]
fn an_unknown_sensor_model_is_refused_before_the_bus_is_touched() {
    refused_before_the_bus(&DISTANCE.replace("sensor = \"ILR1040\"", "sensor = \"ILR9999\""));
}

#[test]
fn an_unknown_key_in_the_device_table_is_refused_before_the_bus_is_touched() {
    refused_before_the_bus(&DISTANCE.replace("sensors = 3", "sensors = 3\nrange = 2"));
}

#[test]
fn an_unknown_key_in_a_signal_table_is_refused_before_the_bus_is_touched() {
    refused_before_the_bus(&DISTANCE.replace("port = 2", "port = 2\nrange = 2"));
}

// -- a sensor model no crate knows --

/// A sensor defined here: little-endian distance, quality "good" when bit 0 of the status byte
/// is set.
struct Probe {
    model: &'static str,
    pd_in_length: u8,
}

const PROBE: Probe = Probe {
    model: "PROBE",
    pd_in_length: 0x85,
};
const PROBE_IDENTITY: (u32, u32) = (77, 9);

impl IoLinkSensor for Probe {
    fn model(&self) -> &'static str {
        self.model
    }

    fn settings(&self) -> PortSettings {
        PortSettings {
            device_id: PROBE_IDENTITY.0,
            vendor_id: PROBE_IDENTITY.1,
            version: 0x11,
            min_cycle_time: 20,
            pd_in_length: self.pd_in_length,
            pd_out_length: 0,
            start: 3,
        }
    }

    fn unit(&self) -> Option<&'static str> {
        Some("um")
    }

    fn decode(&self, process_data: &[u8], status: u8) -> Measurement {
        Measurement {
            value: i32::from_le_bytes([
                process_data[0],
                process_data[1],
                process_data[2],
                process_data[3],
            ]),
            quality: if status & 1 != 0 {
                Quality::Good
            } else {
                Quality::Insufficient
            },
        }
    }

    fn simulated(&self) -> Box<dyn SimIoLinkSensor> {
        Box::new(SimProbe {
            identity: PROBE_IDENTITY,
            value: 0,
            good: false,
        })
    }
}

struct SimProbe {
    identity: (u32, u32),
    value: i32,
    good: bool,
}

impl SimIoLinkSensor for SimProbe {
    fn identity(&self) -> (u32, u32) {
        self.identity
    }

    fn process_data_bytes(&self) -> usize {
        5
    }

    fn exchange(&mut self, _period: Duration, process_data: &mut [u8]) -> u8 {
        process_data[..4].copy_from_slice(&self.value.to_le_bytes());
        u8::from(self.good)
    }
}

fn probe_devices(probe: Probe) -> Devices {
    Devices::new()
        .with(Terminals)
        .with(El6224Factory::new().with_sensor(Ilr1040).with_sensor(probe))
}

fn probe_machine() -> String {
    DISTANCE.replace("sensor = \"ILR1040\"", "sensor = \"PROBE\"")
}

#[test]
fn a_sensor_model_defined_outside_every_crate_reads_on_the_master() {
    let mut rig = Rig::new(&probe_machine(), &probe_devices(PROBE), &RuleKinds::builtin());
    master(&rig, |master| {
        let probe = master.sensor::<SimProbe>(2);
        probe.value = 123_456;
        probe.good = true;
    });
    rig.step();
    assert_eq!(
        measurement(&rig, "DistanceC"),
        Some(Measurement {
            value: 123_456,
            quality: Quality::Good,
        })
    );
    assert_eq!(
        measurement(&rig, "DistanceA").map(|m| m.quality),
        Some(Quality::Insufficient)
    );
}

#[test]
fn a_sensors_unit_is_declared_on_the_targets_of_its_ports() {
    let rig = Rig::new(&probe_machine(), &probe_devices(PROBE), &RuleKinds::builtin());
    let description = &rig.port.description;
    for name in SIGNALS {
        let target = description.target(name).unwrap();
        assert_eq!(
            description.targets[usize::from(target)].unit,
            PROBE.unit(),
            "{name}"
        );
    }
}

#[test]
fn a_sensor_reporting_another_identity_reads_no_measurement() {
    let mut rig = Rig::prepared(&probe_machine(), &probe_devices(PROBE), &RuleKinds::builtin(), |sim| {
        sim.with_device::<SimEl6224, _>(MASTER, |master| {
            master.sensor::<SimProbe>(1).identity = (PROBE_IDENTITY.0 + 1, PROBE_IDENTITY.1)
        })
    })
    .expect("the machine starts");
    rig.step();
    assert_eq!(measurement(&rig, "DistanceB"), None);
    assert!(measurement(&rig, "DistanceA").is_some());
    assert_eq!(rig.condition_edges(MASTER, "port_1_out_of_operation"), (1, 0));
    assert!(
        rig.conditions
            .iter()
            .all(|(source, _, _)| *source == Source::Device(MASTER))
    );
}

#[test]
fn a_sensor_whose_process_data_the_ports_pdo_doesnt_carry_is_refused_before_the_bus_is_touched() {
    let probe = Probe {
        model: "PROBE",
        pd_in_length: 0x84,
    };
    let (error, sim) = refused(&probe_machine(), &probe_devices(probe));
    assert!(matches!(error, StartError::Config(_)), "{error:?}");
    assert!(sim.sdo_writes().is_empty());
}

#[test]
fn a_bit_wise_process_data_length_is_refused_before_the_bus_is_touched() {
    // Reading a bit count as a byte count would misplace every sensor after the first.
    let probe = Probe {
        model: "PROBE",
        pd_in_length: 0x05,
    };
    let (error, sim) = refused(&probe_machine(), &probe_devices(probe));
    assert!(matches!(error, StartError::Config(_)), "{error:?}");
    assert!(sim.sdo_writes().is_empty());
}

// -- invariant, not a behaviour: the device's period code doesn't allocate --

#[test]
fn periods_with_readings_quality_changes_ports_dropping_out_and_failed_exchanges_dont_allocate() {
    let mut rig = started();
    let mut allocations = 0;
    for period in 0..400u32 {
        let port = (period % 3) as usize;
        set_sensor(&rig, port, period as i32 - 200, quality_bits((period % 4) as u8));
        match period % 50 {
            10 => master(&rig, |master| master.unplug(1)),
            20 => master(&rig, |master| master.plug(1)),
            _ => {}
        }
        rig.sim.set_failing(period % 97 == 96);
        allocations += rig.step_counting_allocations();
    }
    assert_eq!(allocations, 0);
}
