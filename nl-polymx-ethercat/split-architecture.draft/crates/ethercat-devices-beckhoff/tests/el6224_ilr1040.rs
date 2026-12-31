//! ILR1040 sensors on an EL6224 on a simulated ring, through the cycle: how a sensor's signals are
//! described, refused machine files, refused start-up writes, and a sensor model defined here
//! rather than in any crate. What the ports read is in `el6224_ports.rs`.

use ethercat_devices_beckhoff::{El6224Factory, SimEl6224, SimTerminal, Terminals};
use ethercat_devices_iolink::smart_sensor::{Measurement, MeasurementType};
use ethercat_devices_iolink::{
    ILR1040, IoLinkSensor, PortSettings, SensorTable, Signal, SignalContent, SimTableSensor, pd_octets,
};
use ethercat_machine_file::{Families, Machine};
use ethercat_port::Value;
use ethercat_realtime::coe::Place;
use ethercat_realtime::{Config, Identity, RealtimeConfig, SimBus, SimDevice, SimHandle, StartError, build};
use ethercat_testkit::{Rig, ring};
use rstest::rstest;
use std::time::Duration;

const DISTANCE: &str = include_str!("machines/distance.toml");
const MASTER: u16 = 1;
/// The machine file's signals, by port.
const SIGNALS: [&str; 3] = ["DistanceA", "DistanceB", "DistanceC"];
/// Each sensor's grade of its distance, named after the sensor.
const QUALITIES: [&str; 3] = ["DistanceA.quality", "DistanceB.quality", "DistanceC.quality"];

fn families() -> Families {
    Families::new().family(Terminals).family(El6224Factory::new().with_sensor(ILR1040))
}

/// The configuration a machine file gives with these device models.
fn config(machine: &str, families: &Families) -> Config {
    ethercat_machine_file::config(machine, families).expect("the machine file loads")
}

/// A master with a simulated ILR1040 in each of its first `count` ports.
fn ilr1040s(count: usize) -> SimEl6224 {
    SimEl6224::new((0..count).map(|_| ILR1040.simulated()).collect())
}

/// The machine file's ring: the coupler, then the master.
fn ring_with(master: impl SimDevice) -> Vec<Box<dyn SimDevice>> {
    ring![SimTerminal::new("EK1100"), master]
}

fn master<R>(rig: &Rig, f: impl FnOnce(&mut SimEl6224) -> R) -> R {
    rig.sim.with_device::<SimEl6224, _>(MASTER, f)
}

fn started() -> Rig {
    let mut rig = Rig::new(config(DISTANCE, &families()), ring_with(ilr1040s(3)));
    rig.step();
    rig
}

fn measurement(rig: &Rig, name: &str) -> Option<f64> {
    match rig.reading(name).value {
        Value::Float(measurement) => measurement,
        other => panic!("{name} reads {other:?}"),
    }
}

fn level(rig: &Rig, name: &str) -> bool {
    match rig.reading(name).value {
        Value::Boolean(level) => level,
        other => panic!("{name} reads {other:?}"),
    }
}

/// The machine file without the signal of port 2.
fn without_port_2() -> String {
    let (before, _) = DISTANCE.split_once("[signal.DistanceC]").unwrap();
    before.to_owned()
}

/// Starts `machine` on the coupler and `master` and returns the error, with the simulated ring it
/// would have run on.
fn refused(machine: &str, master: SimEl6224, families: &Families) -> (StartError, SimHandle) {
    let config = config(machine, families);
    let (bus, sim) = SimBus::with_ring(ring_with(master), config.period());
    let error = build(config, bus, &RealtimeConfig::default()).err().expect("the start fails");
    (error, sim)
}

// -- readings --

#[test]
fn a_sensors_further_signal_and_its_conditions_are_named_after_it_and_described_as_its_parts() {
    let rig = started();
    let description = &rig.port.description;
    for (sensor, quality) in SIGNALS.iter().zip(QUALITIES) {
        let whole = description.target(sensor).unwrap();
        assert_eq!(description.targets[usize::from(whole)].part_of, None, "{sensor}");
        let conditions = ["below_range", "above_range", "out_of_operation"];
        for part in [quality.to_owned()].into_iter().chain(conditions.map(|part| format!("{sensor}.{part}"))) {
            let target = description.target(&part).expect("named after the sensor");
            assert_eq!(description.targets[usize::from(target)].part_of, Some(whole), "{part}");
        }
    }
}

#[test]
fn a_distance_is_a_measurement_in_millimeters_and_its_grade_is_none() {
    let rig = started();
    let description = &rig.port.description;
    let target = |name| &description.targets[usize::from(description.target(name).unwrap())];
    for (distance, quality) in SIGNALS.into_iter().zip(QUALITIES) {
        assert!(target(distance).is_measurement(), "{distance}");
        assert_eq!(target(distance).unit.as_deref(), Some("mm"), "{distance}");
        assert!(!target(quality).is_measurement(), "{quality}");
    }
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

// -- start-up --

#[test]
fn each_populated_port_is_given_the_sensors_settings_and_the_others_none() {
    let rig = started();
    let settings = ILR1040.table().settings;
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
    let empty_port = 0x8030..0x8040;
    assert!(!rig.sim.sdo_writes().iter().any(|write| write.0 == MASTER && empty_port.contains(&write.1)));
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

#[rstest]
#[case::a_mapping(0x1C13, 0x03, "0x1C13:03")]
#[case::a_ports_settings(0x8010, 0x24, "0x8010:24")]
fn a_write_the_master_refuses_stops_the_start_naming_the_device_and_the_object(
    #[case] index: u16,
    #[case] sub: u8,
    #[case] object: &str,
) {
    let mut master = ilr1040s(3);
    master.refuse_write(index, sub);
    let error = Rig::start(config(DISTANCE, &families()), ring_with(master)).err().expect("the start fails");
    let StartError::Bus(message) = error else {
        panic!("expected a bus error, got {error:?}");
    };
    assert!(message.contains(&format!("position {MASTER}")) && message.contains(object), "{message}");
}

// -- machine file --

#[rstest]
#[case::a_sensor_on_a_port_the_master_does_not_have(DISTANCE.replace("port = 2", "port = 4"))]
#[case::two_sensors_on_one_port(without_port_2().replace("{ port = 2,", "{ port = 1,"))]
#[case::an_unknown_sensor_model(DISTANCE.replacen("sensor = \"ILR1040\"", "sensor = \"ILR9999\"", 1))]
#[case::a_signal_on_an_empty_port(DISTANCE.replace("device = 1\nport = 2", "device = 1\nport = 3"))]
#[case::two_signals_on_one_port(DISTANCE.replace("device = 1\nport = 2", "device = 1\nport = 1"))]
#[case::a_distance_stated_as_a_count(DISTANCE.replace("kind = \"float\"", "kind = \"integer\""))]
#[case::an_unknown_key_of_the_device(DISTANCE.replace("sensors = [", "range = 2\nsensors = ["))]
#[case::an_unknown_key_of_a_signal(DISTANCE.replace("device = 1\nport = 2", "device = 1\nport = 2\nrange = 2"))]
fn a_machine_file_the_master_cannot_run_is_refused_before_the_bus_is_touched(#[case] machine: String) {
    let (error, sim) = refused(&machine, ilr1040s(3), &families());
    assert!(matches!(error, StartError::Config(_)), "{error:?}");
    assert!(sim.sdo_writes().is_empty(), "the bus was touched");
}

// -- a sensor model no crate knows --

/// The input process data length of a probe: six octets.
const SIX_OCTETS: u8 = 0x85;
const PROBE_UNIT: &str = "um";

/// A sensor defined here: a distance in its first four octets, and a level `good` in bit 0 of its
/// last one.
fn probe(pd_in_length: u8) -> SensorTable {
    let behind_the_distance = 8 * (pd_octets(pd_in_length) - 4);
    let distance = Measurement {
        number: MeasurementType::Int32,
        at: Place { bit_offset: behind_the_distance, bits: 32 },
        scale: None,
        power_from_device_unit: 0,
    };
    SensorTable {
        model: "PROBE",
        settings: PortSettings {
            device_id: 77,
            vendor_id: 9,
            version: 0x11,
            min_cycle_time: 20,
            pd_in_length,
            pd_out_length: 0,
        },
        signals: vec![
            Signal { name: "distance", unit: Some(PROBE_UNIT), content: SignalContent::Measured(distance) },
            Signal { name: "good", unit: None, content: SignalContent::Level(Place { bit_offset: 0, bits: 1 }) },
        ],
    }
}

/// Has the simulated probe in a port send this.
fn send(rig: &Rig, port: usize, distance: i32, good: bool) {
    master(rig, |master| {
        let process_data = &mut master.sensor::<SimTableSensor>(port).process_data;
        process_data[..4].copy_from_slice(&distance.to_be_bytes());
        *process_data.last_mut().unwrap() = good.into();
    });
}

fn probe_families(probe: SensorTable) -> Families {
    Families::new().family(Terminals).family(El6224Factory::new().with_sensor(ILR1040).with_sensor(probe))
}

/// A master with a simulated probe in each port the machine file populates, which sends the process
/// data this model declares.
fn probes_sending(probe: &SensorTable) -> SimEl6224 {
    SimEl6224::new((0..SIGNALS.len()).map(|_| probe.simulated()).collect())
}

/// The machine file with probes for its sensors.
fn probe_machine() -> String {
    DISTANCE.replace("sensor = \"ILR1040\"", "sensor = \"PROBE\"")
}

#[test]
fn the_simulated_master_of_a_machine_file_holds_the_simulated_sensor_each_port_is_fitted_with() {
    let families = probe_families(probe(SIX_OCTETS));
    let machine = Machine::parse(&probe_machine()).unwrap();
    let mut rig = Rig::new(machine.config(&families), families.simulated_ring(&machine).unwrap());
    send(&rig, 1, 4_321, false);
    rig.step();
    assert_eq!(measurement(&rig, "DistanceB"), Some(4_321.0));
}

#[test]
fn a_sensor_with_process_data_of_another_length_reads_on_every_port() {
    // Nine octets: more than one 32-bit entry and a remainder.
    let probe = probe(0x88);
    let ring = ring_with(probes_sending(&probe));
    let mut rig = Rig::new(config(&probe_machine(), &probe_families(probe)), ring);
    for port in 0..SIGNALS.len() {
        send(&rig, port, 100 + port as i32, port == 1);
    }
    rig.step();
    for (port, name) in SIGNALS.iter().enumerate() {
        assert_eq!(measurement(&rig, name), Some(100.0 + port as f64), "{name}");
        assert_eq!(level(&rig, &format!("{name}.good")), port == 1, "{name}");
    }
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
    let error =
        Rig::start(config(DISTANCE, &families()), ring_with(ShortImage(ilr1040s(3)))).err().expect("the start fails");
    let StartError::Bus(message) = error else {
        panic!("expected a bus error, got {error:?}");
    };
    assert!(message.contains(&format!("position {MASTER}")), "{message}");
}
