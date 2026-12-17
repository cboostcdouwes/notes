//! ILR1040 sensors on an EL6224 on a simulated ring, through the cycle: readings per port, ports
//! dropping out of operation, quality decoding, refused machine files, refused start-up writes,
//! a failed exchange, and a sensor model defined here rather than in any crate.

use ethercat_devices_beckhoff::{El6224Factory, SimEl6224, SimTerminal, Terminals};
use ethercat_devices_iolink::{
    Ilr1040, IoLinkSensor, PortSettings, Signal, SignalKind, SimIlr1040, SimIoLinkSensor,
    pd_octets,
};
use ethercat_port::{Measurement, Origin, Quality, Value};
use ethercat_machine_file::Families;
use ethercat_realtime::{
    Config, Identity, RealtimeConfig, SimBus, SimDevice, SimHandle, StartError, build,
};
use ethercat_testkit::{CountingAllocator, Rig, ring};
use std::time::Duration;

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

const DISTANCE: &str = include_str!("machines/distance.toml");
const MASTER: u16 = 1;
/// The machine file's signals, by port.
const SIGNALS: [&str; 3] = ["DistanceA", "DistanceB", "DistanceC"];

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
    let qualities = [Quality::Acceptable, Quality::Good, Quality::Excellent];
    for (port, _) in SIGNALS.iter().enumerate() {
        set_sensor(&rig, port, 1000 + port as i32, quality_bits(port as u8 + 1));
    }
    rig.step();
    for (port, name) in SIGNALS.iter().enumerate() {
        assert_eq!(
            measurement(&rig, name),
            Some(Measurement {
                value: 1000.0 + port as f64,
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
    assert_eq!(measurement(&rig, "DistanceA").map(|m| m.value), Some(501.0));
    assert_eq!(measurement(&rig, "DistanceC").map(|m| m.value), Some(500.0));
    assert_eq!(rig.edges("DistanceB.out_of_operation"), (1, 0));

    master(&rig, |master| master.plug(1));
    rig.step();
    assert_eq!(measurement(&rig, "DistanceB").map(|m| m.value), Some(500.0));
    assert_eq!(rig.edges("DistanceB.out_of_operation"), (1, 1));
    assert_eq!(rig.edges("DistanceA.out_of_operation"), (0, 0));
}

#[test]
fn a_populated_port_no_signal_reads_still_reports_out_of_operation() {
    let (without_c, _) = DISTANCE.split_once("[signal.DistanceC]").unwrap();
    let mut rig = Rig::new(config(without_c, &families()), ring_with(ilr1040s(3)));
    rig.step();
    master(&rig, |master| master.unplug(2));
    rig.step();
    let condition = format!("EL6224@{MASTER}.port_2.out_of_operation");
    assert_eq!(rig.edges(&condition), (1, 0));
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
    assert_eq!(measurement(&rig, "DistanceC").map(|m| m.value), Some(-1234.0));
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
    assert_eq!(measurement(&rig, "DistanceA").map(|m| m.value), Some(800.0));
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
fn a_master_without_sensors_writes_nothing_and_starts() {
    let (devices, _) = DISTANCE.split_once("sensors = [").unwrap();
    let machine = format!("{devices}sensors = []\n");
    let mut rig = Rig::new(config(&machine, &families()), ring_with(ilr1040s(0)));
    rig.step();
    assert!(rig.sim.sdo_writes().is_empty());
    assert_eq!(rig.sim.exchanges(), 1);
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

/// A sensor defined here: little-endian distance, quality "good" when bit 0 of its last octet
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
        vec![Signal {
            name: "distance",
            kind: SignalKind::Measurement,
            unit: Some(PROBE_UNIT),
        }]
    }

    fn decode(&self, process_data: &[u8], values: &mut [Value]) {
        let status = process_data[process_data.len() - 1];
        values[0] = Value::Measurement(Some(Measurement {
            value: f64::from(i32::from_le_bytes([
                process_data[0],
                process_data[1],
                process_data[2],
                process_data[3],
            ])),
            quality: if status & 1 != 0 {
                Quality::Good
            } else {
                Quality::Insufficient
            },
        }));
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
    SimEl6224::new(
        (0..SIGNALS.len())
            .map(|_| {
                Box::new(SimProbe {
                    identity: PROBE_IDENTITY,
                    octets: pd_octets(probe.pd_in_length),
                    value: 0,
                    good: false,
                }) as Box<dyn SimIoLinkSensor>
            })
            .collect(),
    )
}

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
    assert_eq!(
        measurement(&rig, "DistanceC"),
        Some(Measurement {
            value: 123_456.0,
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
    let rig = Rig::new(config(&probe_machine(), &probe_families(PROBE)), ring_with(probes()));
    let description = &rig.port.description;
    for name in SIGNALS {
        let target = description.target(name).unwrap();
        assert_eq!(
            description.targets[usize::from(target)].unit,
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
        assert_eq!(
            measurement(&rig, name),
            Some(Measurement {
                value: 100.0 + port as f64,
                quality: if port == 1 { Quality::Good } else { Quality::Insufficient },
            }),
            "{name}"
        );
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

#[test]
fn a_signal_naming_a_signal_the_sensor_does_not_have_is_refused_before_the_bus_is_touched() {
    refused_before_the_bus(&DISTANCE.replace("device = 1\nport = 2", "device = 1\nport = 2\nsignal = \"speed\""));
}

#[test]
fn a_signal_may_name_the_only_signal_of_its_sensor() {
    let machine = DISTANCE.replace("device = 1\nport = 2", "device = 1\nport = 2\nsignal = \"distance\"");
    let mut rig = Rig::new(config(&machine, &families()), ring_with(ilr1040s(3)));
    set_sensor(&rig, 2, 42, quality_bits(2));
    rig.step();
    assert_eq!(measurement(&rig, "DistanceC").map(|m| m.value), Some(42.0));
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
    assert_eq!(
        measurement(&rig, "Laser"),
        Some(Measurement {
            value: 1500.0,
            quality: Quality::Excellent,
        })
    );
    assert_eq!(
        measurement(&rig, "Probe"),
        Some(Measurement {
            value: -77.0,
            quality: Quality::Good,
        })
    );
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
