//! ILR1040 sensors on an EL6224 on a simulated ring, through the cycle: readings per port, ports
//! dropping out of operation, the quality signal, refused machine files, refused start-up writes,
//! a failed exchange, and a sensor model defined here rather than in any crate.

use ethercat_devices_beckhoff::{El6224Factory, SimEl6224, SimTerminal, Terminals};
use ethercat_devices_iolink::smart_sensor::{Measured, SimProfileSensor};
use ethercat_devices_iolink::{
    Ilr1040, Ilr1040ByProfile, IoLinkSensor, PortSettings, Signal, SignalKind, SimIlr1040,
    SimIoLinkSensor, SimulatedSensor, pd_octets,
};
use ethercat_port::{Origin, Value};
use ethercat_machine_file::{Families, Machine};
use ethercat_realtime::{
    Config, Identity, RealtimeConfig, SimBus, SimDevice, SimHandle, StartError, build,
};
use ethercat_testkit::{CountingAllocator, Rig, ring};
use std::time::Duration;

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

const DISTANCE: &str = include_str!("machines/distance.toml");
const TWO_MODELS: &str = include_str!("machines/distance_two_models.toml");
const MASTER: u16 = 1;
/// The machine file's signals, by port.
const SIGNALS: [&str; 3] = ["DistanceA", "DistanceB", "DistanceC"];
/// Each sensor's grade of its distance, named after the sensor.
const QUALITIES: [&str; 3] = ["DistanceA.quality", "DistanceB.quality", "DistanceC.quality"];

fn families() -> Families {
    Families::new()
        .family(Terminals)
        .family(El6224Factory::new().with_sensor(Ilr1040))
}

/// The configuration a machine file gives with these device models.
fn config(machine: &str, families: &Families) -> Config {
    ethercat_machine_file::config(machine, families).expect("the machine file loads")
}

/// A master with a simulated ILR1040 in each of its first `count` ports.
fn ilr1040s(count: usize) -> SimEl6224 {
    SimEl6224::new(
        (0..count)
            .map(|_| Box::new(SimIlr1040::new()) as Box<dyn SimIoLinkSensor>)
            .collect(),
    )
}

/// The machine file's ring: the coupler, then the master.
fn ring_with(master: impl SimDevice) -> Vec<Box<dyn SimDevice>> {
    ring![SimTerminal::new("EK1100"), master]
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
    let mut rig = Rig::new(config(DISTANCE, &families()), ring_with(ilr1040s(3)));
    rig.step();
    rig
}

fn measurement(rig: &Rig, name: &str) -> Option<f64> {
    match rig.reading(name).value {
        Value::Measurement(measurement) => measurement,
        other => panic!("{name} reads {other:?}"),
    }
}

fn number(rig: &Rig, name: &str) -> i32 {
    match rig.reading(name).value {
        Value::Number(number) => number,
        other => panic!("{name} reads {other:?}"),
    }
}

fn level(rig: &Rig, name: &str) -> bool {
    match rig.reading(name).value {
        Value::Digital(level) => level,
        other => panic!("{name} reads {other:?}"),
    }
}

/// The machine file without the signal of port 2.
fn without_port_2() -> String {
    let (before, _) = DISTANCE.split_once("[signal.DistanceC]").unwrap();
    before.to_owned()
}

/// The status byte of an ILR1040 reporting this quality in bits 2-3.
fn quality_bits(quality: u8) -> u8 {
    quality << 2
}

/// Starts `machine` on the coupler and `master` and returns the error, with the simulated ring it
/// would have run on.
fn refused(machine: &str, master: SimEl6224, families: &Families) -> (StartError, SimHandle) {
    let config = config(machine, families);
    let (bus, sim) = SimBus::with_ring(ring_with(master), config.period());
    let error = build(config, bus, &RealtimeConfig::default())
        .err()
        .expect("the start fails");
    (error, sim)
}

fn refused_before_the_bus(machine: &str) {
    let (error, sim) = refused(machine, ilr1040s(3), &families());
    assert!(matches!(error, StartError::Config(_)), "{error:?}");
    assert!(sim.sdo_writes().is_empty(), "the bus was touched");
}

// -- readings --

#[test]
fn each_populated_port_reads_its_own_sensors_distance_and_quality() {
    let mut rig = started();
    for (port, _) in SIGNALS.iter().enumerate() {
        set_sensor(&rig, port, 1000 + port as i32, quality_bits(port as u8 + 1));
    }
    rig.step();
    for (port, name) in SIGNALS.iter().enumerate() {
        assert_eq!(measurement(&rig, name), Some(1000.0 + port as f64), "{name}");
        assert_eq!(number(&rig, QUALITIES[port]), port as i32 + 1, "{name}");
        assert_eq!(rig.reading(name).fresh_at, rig.state.as_ref().map(|s| s.period));
    }
}

#[test]
fn one_master_takes_an_ilr1040_by_either_model_and_both_read_one_distance_alike() {
    let families = Families::new()
        .family(Terminals)
        .family(El6224Factory::new().with_sensor(Ilr1040).with_sensor(Ilr1040ByProfile));
    let sensors = vec![Ilr1040.simulated(), Ilr1040ByProfile.simulated()];
    let mut rig = Rig::new(config(TWO_MODELS, &families), ring_with(SimEl6224::new(sensors)));
    rig.step();

    // The same count from both sensors, with a scale octet of 0 from the profile's.
    let distance = 1234;
    master(&rig, |master| {
        master.sensor::<SimIlr1040>(0).distance = distance;
        master.sensor::<SimProfileSensor>(1).channels[0].measured = Measured::Value(distance.into());
    });
    rig.step();
    for name in ["DistanceA", "DistanceB"] {
        assert_eq!(measurement(&rig, name), Some(distance.into()), "{name}");
        assert!(!level(&rig, &format!("{name}.out_of_operation")), "{name}");
    }
    // What only the profile's model tells.
    assert!(rig.port.description.target("DistanceA.below_range").is_none());
    assert!(!level(&rig, "DistanceB.below_range"));
}

#[test]
fn a_sensors_further_signal_and_its_condition_are_named_after_it_and_described_as_its_parts() {
    let rig = started();
    let description = &rig.port.description;
    for (sensor, quality) in SIGNALS.iter().zip(QUALITIES) {
        let whole = description.target(sensor).unwrap();
        assert_eq!(description.targets[usize::from(whole)].part_of, None, "{sensor}");
        for part in [quality.to_owned(), format!("{sensor}.out_of_operation")] {
            let target = description.target(&part).expect("named after the sensor");
            assert_eq!(description.targets[usize::from(target)].part_of, Some(whole), "{part}");
        }
    }
}

#[test]
fn a_distance_with_a_scale_in_its_signals_table_reads_as_a_decimal_in_that_unit() {
    let first = "device = 1\nkind = \"measurement\"\nport = 0\n";
    assert!(DISTANCE.contains(first));
    // Ten of the sensor's counts to the centimetre.
    let in_cm = format!("{first}unit = \"cm\"\nscale = {{ device = 10 }}\n");
    let machine = DISTANCE.replace(first, &in_cm);
    let mut rig = Rig::new(config(&machine, &families()), ring_with(ilr1040s(3)));
    for port in 0..2 {
        set_sensor(&rig, port, 1234, quality_bits(1));
    }
    rig.step();
    assert_eq!(measurement(&rig, SIGNALS[0]), Some(123.4));
    assert_eq!(measurement(&rig, SIGNALS[1]), Some(1234.0), "the sensor without a scale");
    let description = &rig.port.description;
    let scaled = description.target(SIGNALS[0]).unwrap();
    assert_eq!(description.targets[usize::from(scaled)].unit.as_deref(), Some("cm"));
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
    assert_eq!(measurement(&rig, "DistanceA"), Some(501.0));
    assert_eq!(measurement(&rig, "DistanceC"), Some(500.0));
    assert_eq!(rig.edges("DistanceB.out_of_operation"), (1, 0));

    master(&rig, |master| master.plug(1));
    rig.step();
    assert_eq!(measurement(&rig, "DistanceB"), Some(500.0));
    assert_eq!(rig.edges("DistanceB.out_of_operation"), (1, 1));
    assert_eq!(rig.edges("DistanceA.out_of_operation"), (0, 0));
}

#[test]
fn a_port_out_of_operation_keeps_its_last_quality_which_goes_stale() {
    let mut rig = started();
    set_sensor(&rig, 1, 500, quality_bits(2));
    rig.step();
    let before = rig.reading(QUALITIES[1]);
    master(&rig, |master| master.unplug(1));
    set_sensor(&rig, 1, 500, quality_bits(3));
    rig.steps(2);
    assert_eq!(rig.reading(QUALITIES[1]).value, before.value);
    assert_eq!(rig.reading(QUALITIES[1]).fresh_at, before.fresh_at);
    assert_eq!(rig.edges("DistanceB.out_of_operation"), (1, 0));
}

#[test]
fn a_populated_port_no_signal_reads_still_reports_out_of_operation() {
    let mut rig = Rig::new(config(&without_port_2(), &families()), ring_with(ilr1040s(3)));
    rig.step();
    master(&rig, |master| master.unplug(2));
    rig.step();
    let condition = format!("EL6224@{MASTER}.port_2.out_of_operation");
    assert_eq!(rig.edges(&condition), (1, 0));
}

#[test]
fn the_quality_reads_as_the_number_in_bits_2_and_3_of_the_status_octet() {
    let mut rig = started();
    for quality in 0..4u8 {
        set_sensor(&rig, 0, 1, quality_bits(quality));
        rig.step();
        assert_eq!(number(&rig, QUALITIES[0]), i32::from(quality));
    }
}

#[test]
fn the_other_bits_of_the_status_octet_leave_the_quality_as_it_is() {
    let mut rig = started();
    for quality in [0, 3] {
        set_sensor(&rig, 0, 1, quality_bits(quality) | !quality_bits(3));
        rig.step();
        assert_eq!(number(&rig, QUALITIES[0]), i32::from(quality));
    }
}

#[test]
fn a_change_of_the_quality_is_an_event_and_a_change_of_the_distance_is_not() {
    let mut rig = started();
    set_sensor(&rig, 0, 1, quality_bits(1));
    rig.step();
    rig.changes.clear();
    set_sensor(&rig, 0, 2, quality_bits(1));
    rig.step();
    assert!(rig.changes.is_empty(), "{:?}", rig.changes);
    set_sensor(&rig, 0, 2, quality_bits(2));
    rig.step();
    let quality = rig.port.description.target(QUALITIES[0]).unwrap();
    assert_eq!(rig.changes, [(quality, Value::Number(2))]);
}

#[test]
fn a_negative_distance_reads_negative() {
    let mut rig = started();
    set_sensor(&rig, 2, -1234, quality_bits(3));
    rig.step();
    assert_eq!(measurement(&rig, "DistanceC"), Some(-1234.0));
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
    assert_eq!(measurement(&rig, "DistanceA"), Some(800.0));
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
        assert_eq!(written(block, 0x28).len(), 1);
    }
    assert!(written(0x8030, 0x28).is_empty());
}

#[test]
fn a_master_without_sensors_starts_whichever_process_data_it_assigns_at_power_on() {
    let (devices, _) = DISTANCE.split_once("sensors = [").unwrap();
    let machine = format!("{devices}sensors = []\n");
    let every_ports: Vec<u16> = (0x1A00..0x1A04).chain([0x1A80]).collect();
    for at_power_on in [vec![0x1A80], every_ports] {
        let mut master = ilr1040s(0);
        master.assign_at_power_on(&at_power_on);
        let mut rig = Rig::new(config(&machine, &families()), ring_with(master));
        rig.step();
        assert_eq!(rig.sim.exchanges(), 1, "{at_power_on:x?}");
    }
}

#[test]
fn a_distance_the_sensor_sends_a_substitute_value_for_is_none() {
    let mut rig = started();
    // The sensor's manual, page 5: below its range, above it, and no measurement data.
    for substitute in [-2_147_483_640, 2_147_483_640, 2_147_483_644] {
        set_sensor(&rig, 0, substitute, quality_bits(2));
        rig.step();
        assert_eq!(measurement(&rig, SIGNALS[0]), None, "{substitute}");
        assert_eq!(number(&rig, QUALITIES[0]), 2);
    }
    set_sensor(&rig, 0, -1234, quality_bits(2));
    rig.step();
    assert_eq!(measurement(&rig, SIGNALS[0]), Some(-1234.0));
}

#[test]
fn a_mapping_write_the_master_refuses_stops_the_start_naming_the_device() {
    let mut master = ilr1040s(3);
    master.refuse_write(0x1C13, 0x03);
    let error = Rig::start(config(DISTANCE, &families()), ring_with(master))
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
    let mut master = ilr1040s(3);
    master.refuse_write(0x8010, 0x24);
    let error = Rig::start(config(DISTANCE, &families()), ring_with(master))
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
fn a_sensor_on_a_port_the_master_does_not_have_is_refused_before_the_bus_is_touched() {
    let machine = DISTANCE.replace("{ port = 2,", "{ port = 4,");
    refused_before_the_bus(&machine);
}

#[test]
fn two_sensors_on_one_port_are_refused_before_the_bus_is_touched() {
    refused_before_the_bus(&DISTANCE.replace("{ port = 2,", "{ port = 1,"));
}

#[test]
fn a_signal_on_an_unpopulated_port_is_refused_before_the_bus_is_touched() {
    refused_before_the_bus(&DISTANCE.replace("device = 1\nport = 2", "device = 1\nport = 3"));
}

#[test]
fn two_signals_on_one_port_are_refused_before_the_bus_is_touched() {
    refused_before_the_bus(&DISTANCE.replace("device = 1\nport = 2", "device = 1\nport = 1"));
}

#[test]
fn an_unknown_sensor_model_is_refused_before_the_bus_is_touched() {
    refused_before_the_bus(&DISTANCE.replace("{ port = 1, sensor = \"ILR1040\"", "{ port = 1, sensor = \"ILR9999\""));
}

#[test]
fn an_unknown_key_in_the_device_table_is_refused_before_the_bus_is_touched() {
    refused_before_the_bus(&DISTANCE.replace("sensors = [", "range = 2\nsensors = ["));
}

#[test]
fn an_unknown_key_in_a_signal_table_is_refused_before_the_bus_is_touched() {
    refused_before_the_bus(&DISTANCE.replace("device = 1\nport = 2", "device = 1\nport = 2\nrange = 2"));
}

// -- a sensor model no crate knows --

/// A sensor defined here: a little-endian distance, and a level `good` in bit 0 of its last
/// octet.
struct Probe {
    model: &'static str,
    pd_in_length: u8,
}

const PROBE: Probe = Probe {
    model: "PROBE",
    pd_in_length: 0x85,
};
const PROBE_IDENTITY: (u32, u32) = (77, 9);
const PROBE_UNIT: &str = "um";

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
        }
    }

    fn signals(&self) -> Vec<Signal> {
        vec![
            Signal {
                name: "distance",
                kind: SignalKind::Measurement,
                unit: Some(PROBE_UNIT),
            },
            Signal {
                name: "good",
                kind: SignalKind::DigitalIn,
                unit: None,
            },
        ]
    }

    fn decode(&self, process_data: &[u8], values: &mut [Value]) {
        values[0] = Value::Measurement(Some(f64::from(i32::from_le_bytes([
            process_data[0],
            process_data[1],
            process_data[2],
            process_data[3],
        ]))));
        values[1] = Value::Digital(process_data[process_data.len() - 1] & 1 != 0);
    }
}

struct SimProbe {
    identity: (u32, u32),
    octets: usize,
    value: i32,
    good: bool,
}

impl SimIoLinkSensor for SimProbe {
    fn identity(&self) -> (u32, u32) {
        self.identity
    }

    fn process_data_bytes(&self) -> usize {
        self.octets
    }

    fn exchange(&mut self, _period: Duration, _outputs: &[u8], process_data: &mut [u8]) {
        process_data[..4].copy_from_slice(&self.value.to_le_bytes());
        process_data[self.octets - 1] = u8::from(self.good);
    }
}

/// A simulated probe that sends the process data this model declares.
impl SimulatedSensor for Probe {
    fn simulated(&self) -> Box<dyn SimIoLinkSensor> {
        Box::new(SimProbe {
            identity: PROBE_IDENTITY,
            octets: pd_octets(self.pd_in_length),
            value: 0,
            good: false,
        })
    }
}

fn probe_families(probe: Probe) -> Families {
    Families::new()
        .family(Terminals)
        .family(El6224Factory::new().with_sensor(Ilr1040).with_sensor(probe))
}

/// A master with a simulated probe in each port the machine file populates.
fn probes() -> SimEl6224 {
    probes_sending(&PROBE)
}

/// The same, with probes that send the process data this model declares.
fn probes_sending(probe: &Probe) -> SimEl6224 {
    SimEl6224::new((0..SIGNALS.len()).map(|_| probe.simulated()).collect())
}

/// The machine file with probes for its sensors.
fn probe_machine() -> String {
    DISTANCE.replace("sensor = \"ILR1040\"", "sensor = \"PROBE\"")
}

#[test]
fn a_sensor_model_defined_outside_every_crate_reads_on_the_master() {
    let mut rig = Rig::new(config(&probe_machine(), &probe_families(PROBE)), ring_with(probes()));
    master(&rig, |master| {
        let probe = master.sensor::<SimProbe>(2);
        probe.value = 123_456;
        probe.good = true;
    });
    rig.step();
    assert_eq!(measurement(&rig, "DistanceC"), Some(123_456.0));
    assert!(level(&rig, "DistanceC.good"));
    assert!(!level(&rig, "DistanceA.good"));
}

#[test]
fn the_simulated_master_of_a_machine_file_holds_the_simulated_sensor_each_port_is_fitted_with() {
    let families = probe_families(PROBE);
    let machine = Machine::parse(&probe_machine()).unwrap();
    let mut rig = Rig::new(machine.config(&families), families.simulated_ring(&machine).unwrap());
    master(&rig, |master| master.sensor::<SimProbe>(1).value = 4_321);
    rig.step();
    assert_eq!(measurement(&rig, "DistanceB"), Some(4_321.0));
}

#[test]
fn a_sensors_unit_is_declared_on_the_targets_of_its_ports() {
    let rig = Rig::new(config(&probe_machine(), &probe_families(PROBE)), ring_with(probes()));
    let description = &rig.port.description;
    for name in SIGNALS {
        let target = description.target(name).unwrap();
        assert_eq!(
            description.targets[usize::from(target)].unit.as_deref(),
            Some(PROBE_UNIT),
            "{name}"
        );
    }
}

#[test]
fn a_sensor_reporting_another_identity_reads_no_measurement() {
    let mut master = probes();
    master.sensor::<SimProbe>(1).identity = (PROBE_IDENTITY.0 + 1, PROBE_IDENTITY.1);
    let mut rig = Rig::new(config(&probe_machine(), &probe_families(PROBE)), ring_with(master));
    rig.step();
    assert_eq!(measurement(&rig, "DistanceB"), None);
    assert!(measurement(&rig, "DistanceA").is_some());
    assert_eq!(rig.edges("DistanceB.out_of_operation"), (1, 0));
    let targets = &rig.port.description.targets;
    assert!(
        rig.changes
            .iter()
            .map(|(target, _)| &targets[usize::from(*target)])
            .filter(|target| target.origin == Origin::Virtual)
            .all(|target| target.device == Some(MASTER))
    );
}

#[test]
fn a_sensor_with_process_data_of_another_length_reads_on_every_port() {
    // Nine octets: more than one 32-bit entry and a remainder.
    let probe = Probe {
        model: "PROBE",
        pd_in_length: 0x88,
    };
    let ring = ring_with(probes_sending(&probe));
    let mut rig = Rig::new(config(&probe_machine(), &probe_families(probe)), ring);
    for port in 0..SIGNALS.len() {
        master(&rig, |master| {
            let probe = master.sensor::<SimProbe>(port);
            probe.value = 100 + port as i32;
            probe.good = port == 1;
        });
    }
    rig.step();
    for (port, name) in SIGNALS.iter().enumerate() {
        assert_eq!(measurement(&rig, name), Some(100.0 + port as f64), "{name}");
        assert_eq!(level(&rig, &format!("{name}.good")), port == 1, "{name}");
    }
}

#[test]
fn a_sensor_sending_another_length_than_its_port_is_told_reads_no_measurement() {
    let shorter = Probe {
        model: "PROBE",
        pd_in_length: 0x84,
    };
    let mut rig = Rig::new(
        config(&probe_machine(), &probe_families(PROBE)),
        ring_with(probes_sending(&shorter)),
    );
    rig.step();
    assert_eq!(measurement(&rig, "DistanceA"), None);
    assert_eq!(rig.edges("DistanceA.out_of_operation"), (1, 0));
}

// -- a model per port --

/// The ILR1040 on port 0, the probe on port 3, nothing on the ports between.
fn mixed_machine() -> String {
    let (devices, _) = DISTANCE.split_once("sensors = [").unwrap();
    format!(
        "{devices}sensors = [\n    \
             {{ port = 3, sensor = \"PROBE\" }},\n    \
             {{ port = 0, sensor = \"ILR1040\" }},\n]\n\
         [signal.Laser]\ndevice = 1\nport = 0\n\
         [signal.Probe]\ndevice = 1\nport = 3\n"
    )
}

fn mixed_ring() -> Vec<Box<dyn SimDevice>> {
    let probe = SimProbe {
        identity: PROBE_IDENTITY,
        octets: pd_octets(PROBE.pd_in_length),
        value: 0,
        good: true,
    };
    ring_with(SimEl6224::on_ports(vec![
        (0, Box::new(SimIlr1040::new()) as Box<dyn SimIoLinkSensor>),
        (3, Box::new(probe)),
    ]))
}

#[test]
fn each_port_reads_the_model_fitted_to_it() {
    let mut rig = Rig::new(config(&mixed_machine(), &probe_families(PROBE)), mixed_ring());
    set_sensor(&rig, 0, 1500, quality_bits(3));
    master(&rig, |master| master.sensor::<SimProbe>(3).value = -77);
    rig.step();
    assert_eq!(measurement(&rig, "Laser"), Some(1500.0));
    assert_eq!(number(&rig, "Laser.quality"), 3);
    assert_eq!(measurement(&rig, "Probe"), Some(-77.0));
    assert!(level(&rig, "Probe.good"));
}

#[test]
fn a_port_no_sensor_is_fitted_to_is_given_no_settings() {
    let mut rig = Rig::new(config(&mixed_machine(), &probe_families(PROBE)), mixed_ring());
    rig.step();
    let blocks: Vec<u16> = rig
        .sim
        .sdo_writes()
        .into_iter()
        .filter(|w| w.0 == MASTER && (0x8000..0x8040).contains(&w.1))
        .map(|w| w.1)
        .collect();
    assert!(blocks.contains(&0x8000) && blocks.contains(&0x8030), "{blocks:04X?}");
    assert!(!blocks.contains(&0x8010) && !blocks.contains(&0x8020), "{blocks:04X?}");
}

/// A master that grants one input byte less than its assignment lays out.
struct ShortImage(SimEl6224);

impl SimDevice for ShortImage {
    fn identity(&self) -> Identity {
        self.0.identity()
    }

    fn image_sizes(&self) -> (usize, usize) {
        let (inputs, outputs) = self.0.image_sizes();
        (inputs - 1, outputs)
    }

    fn sdo_read(&mut self, index: u16, sub: u8) -> Result<Vec<u8>, u32> {
        self.0.sdo_read(index, sub)
    }

    fn sdo_write(&mut self, index: u16, sub: u8, data: &[u8]) -> Result<(), u32> {
        self.0.sdo_write(index, sub, data)
    }

    fn enter_safe_op(&mut self) -> Result<(), String> {
        self.0.enter_safe_op()
    }

    fn exchange(&mut self, outputs: &[u8], inputs: &mut [u8], period: Duration) {
        self.0.exchange(outputs, inputs, period)
    }
}

#[test]
fn an_input_image_other_than_the_populated_ports_need_stops_the_start_naming_the_device() {
    let error = Rig::start(config(DISTANCE, &families()), ring_with(ShortImage(ilr1040s(3))))
        .err()
        .expect("the start fails");
    let StartError::Bus(message) = error else {
        panic!("expected a bus error, got {error:?}");
    };
    assert!(message.contains(&format!("position {MASTER}")), "{message}");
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
