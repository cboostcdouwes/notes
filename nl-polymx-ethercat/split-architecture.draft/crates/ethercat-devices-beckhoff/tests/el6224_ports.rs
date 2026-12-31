//! The ports of an EL6224 as one system: whatever its sensors measure, whichever of them drop out
//! or were never the expected ones, whatever the master reports of a port, and whichever exchanges
//! fail, every signal of a port reads as
//! the table in [`Port::reads`] says.

use ethercat_devices_beckhoff::{El6224Factory, SimEl6224, SimTerminal, Terminals};
use ethercat_devices_iolink::smart_sensor::{
    Input, Measured, MeasurementUnit, Output, ProfileSensor, SimProfileSensor,
};
use ethercat_devices_iolink::{ILR1040, SimIoLinkSensor};
use ethercat_machine_file::Families;
use ethercat_port::Value;
use ethercat_testkit::log_lines::ReadLog;
use ethercat_testkit::{CountingAllocator, Rig, ring};
use proptest::prelude::*;
use tracing::Level;

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

/// The laser sensor on port 0, nothing on port 1, a sensor that takes a control signal on each of
/// ports 2 and 3.
const MACHINE: &str = r#"
machine = "ports"
period_us = 10000

[[device]]
position = 0
model = "EK1100"

[[device]]
position = 1
model = "EL6224"
sensors = [
    { port = 0, sensor = "ILR1040" },
    { port = 2, sensor = "PROFILED" },
    { port = 3, sensor = "PROFILED" },
]

[signal.Laser]
device = 1
port = 0

[signal.LevelA]
device = 1
port = 2

[signal.LevelB]
device = 1
port = 3
"#;
const MASTER: u16 = 1;
const LASER: usize = 0;
/// The fitted ports, each with its signal.
const PORTS: [(usize, &str); 3] = [(LASER, "Laser"), (2, "LevelA"), (3, "LevelB")];

const PROFILED: ProfileSensor = ProfileSensor {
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

/// What a sensor has in front of it and says about it.
#[derive(Debug, Clone, Copy)]
struct Measures {
    distance: Measured,
    switching: [bool; 2],
    /// The laser's.
    quality: u8,
    /// The other sensors'.
    uncertain: bool,
}

/// The sensor plugged into a port at the start.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Plugged {
    Expected,
    Nothing,
    AnotherIdentity,
    AnotherLength,
}

#[derive(Debug, Clone, Copy)]
enum Happens {
    Measures(usize, Measures),
    Unplug(usize),
    Plug(usize),
    /// The master puts these bits beside the port's mode: invalid process data, an error.
    Reports(usize, u8),
    /// A client's command to the control signal of a port, which switches its sensor off.
    Control(usize, bool),
}

/// One thing that happens to a port (its place in [`PORTS`]), in a period whose exchange works,
/// after so many whose exchange fails.
type Step = (usize, Happens);

fn history() -> impl Strategy<Value = Vec<Step>> {
    let distance = prop_oneof![
        4 => (-30_000..=30_000).prop_map(|count: i32| Measured::Value(count.into())),
        1 => Just(Measured::BelowRange),
        1 => Just(Measured::AboveRange),
        1 => Just(Measured::Nothing),
    ];
    let measures = (distance, any::<[bool; 2]>(), 0..4u8, any::<bool>())
        .prop_map(|(distance, switching, quality, uncertain)| Measures { distance, switching, quality, uncertain });
    let port = 0..PORTS.len();
    // Bit 3 and the high nibble; the three bits below are the mode.
    let diagnostics = prop_oneof![1 => Just(0), 2 => (1..32u8).prop_map(|bits| bits << 3)];
    let happens = prop_oneof![
        4 => (port.clone(), measures).prop_map(|(port, measures)| Happens::Measures(port, measures)),
        1 => port.clone().prop_map(Happens::Unplug),
        2 => port.clone().prop_map(Happens::Plug),
        2 => (port, diagnostics).prop_map(|(port, bits)| Happens::Reports(port, bits)),
        2 => (LASER + 1..PORTS.len(), any::<bool>()).prop_map(|(port, off)| Happens::Control(port, off)),
    ];
    let failing = prop_oneof![4 => Just(0), 1 => 1..4usize];
    prop::collection::vec((failing, happens), 1..60)
}

fn plugged() -> impl Strategy<Value = [Plugged; PORTS.len()]> {
    prop::array::uniform3(prop_oneof![
        6 => Just(Plugged::Expected),
        1 => Just(Plugged::Nothing),
        1 => Just(Plugged::AnotherIdentity),
        1 => Just(Plugged::AnotherLength),
    ])
}

/// One fitted port, as far as its signals depend on it.
struct Port {
    /// The sensor in it is the expected one.
    expected: bool,
    plugged: bool,
    /// What the master reports beside the port's mode.
    diagnostics: u8,
    measures: Measures,
    /// The control signal as commanded.
    switched_off: bool,
    /// What the sensor sent last, and in which period; `None` before it ever did.
    sent: Option<(Measures, u64)>,
}

impl Port {
    fn operates(&self) -> bool {
        self.expected && self.plugged && self.diagnostics == 0
    }

    /// An exchange that works, in this period.
    fn exchange(&mut self, period: u64) {
        if self.operates() {
            let off = Measures { distance: Measured::Nothing, switching: [false; 2], ..self.measures };
            self.sent = Some((if self.switched_off { off } else { self.measures }, period));
        }
    }

    /// The table: each signal of the port with what it reads and the period it is fresh of, after
    /// the last working exchange, that of the period `exchanged`; `period` is this one. A value of
    /// `None` is not known, and only its freshness is told. A condition is always fresh.
    ///
    /// | | in operation | out of operation |
    /// |---|---|---|
    /// | a measurement | what the sensor sent | none |
    /// | below range, above range | the side the sensor told | off |
    /// | a level, a number | what the sensor sent | what it sent last, as old as that is |
    /// | the control signal | as commanded | the same, as old as the last operation |
    /// | out of operation | off | on |
    fn reads(&self, laser: bool, exchanged: u64, period: u64) -> Vec<(&'static str, Option<Value>, Option<u64>)> {
        let level = |level| Some(Value::Boolean(level));
        let now = self.sent.filter(|_| self.operates()).map(|(sent, _)| sent.distance);
        let distance = match now {
            Some(Measured::Value(distance)) => Some(distance),
            _ => None,
        };
        let last = self.sent.map(|(_, period)| period);
        let of_last = |read: fn(Measures) -> Value| self.sent.map(|(sent, _)| read(sent));
        let mut reads = vec![
            ("", Some(Value::Float(distance)), Some(exchanged)),
            (".below_range", level(now == Some(Measured::BelowRange)), Some(period)),
            (".above_range", level(now == Some(Measured::AboveRange)), Some(period)),
            (".out_of_operation", level(!self.operates()), Some(period)),
            (".SSC.1", of_last(|sent| Value::Boolean(sent.switching[0])), last),
            (".SSC.2", of_last(|sent| Value::Boolean(sent.switching[1])), last),
        ];
        match laser {
            true => reads.push((".quality", of_last(|sent| Value::Integer(sent.quality.into())), last)),
            false => reads.extend([
                (".Uncertainty", of_last(|sent| Value::Boolean(sent.uncertain)), last),
                (".CSC", level(self.switched_off), last),
            ]),
        }
        reads
    }
}

fn sensor(port: usize, plugged: Plugged) -> Box<dyn SimIoLinkSensor> {
    let other = match plugged {
        Plugged::Expected | Plugged::Nothing if port == LASER => ILR1040,
        Plugged::Expected | Plugged::Nothing => PROFILED,
        Plugged::AnotherIdentity => ProfileSensor { device_id: PROFILED.device_id + 1, ..PROFILED },
        Plugged::AnotherLength => ProfileSensor { input: Input::Pdi8Bool2, ..PROFILED },
    };
    Box::new(SimProfileSensor::new(&other))
}

fn started(plugged: [Plugged; PORTS.len()]) -> Rig {
    let sensors = PORTS.iter().zip(plugged).map(|(&(port, _), plugged)| (port, sensor(port, plugged)));
    let mut master = SimEl6224::on_ports(sensors.collect());
    for (&(port, _), _) in PORTS.iter().zip(plugged).filter(|(_, plugged)| *plugged == Plugged::Nothing) {
        master.unplug(port);
    }
    let master_model = El6224Factory::new().with_sensor(ILR1040).with_sensor(PROFILED);
    let families = Families::new().family(Terminals).family(master_model);
    let config = ethercat_machine_file::config(MACHINE, &families).expect("the machine file loads");
    Rig::new(config, ring![SimTerminal::new("EK1100"), master])
}

/// Tells the simulated sensor in a port what it measures.
fn measure(master: &mut SimEl6224, port: usize, measures: Measures) {
    let Measures { distance, switching, quality, uncertain } = measures;
    let sensor = master.sensor::<SimProfileSensor>(port);
    let channel = &mut sensor.channels[0];
    (channel.measured, channel.switching, channel.uncertain) = (distance, switching, uncertain);
    if port == LASER {
        // It measures in meters and is read in millimeters.
        if let Measured::Value(millimeters) = distance {
            channel.measured = Measured::Value(millimeters / 1000.0);
        }
        sensor.own_numbers = vec![quality.into()];
    }
}

struct System {
    rig: Rig,
    ports: [Port; PORTS.len()],
    /// The last period whose exchange worked.
    exchanged: u64,
}

impl System {
    fn started(plugged: [Plugged; PORTS.len()]) -> System {
        let still = Measures { distance: Measured::Value(0.0), switching: [false; 2], quality: 0, uncertain: false };
        let ports = plugged.map(|plugged| Port {
            expected: matches!(plugged, Plugged::Expected | Plugged::Nothing),
            plugged: plugged != Plugged::Nothing,
            diagnostics: 0,
            measures: still,
            switched_off: false,
            sent: None,
        });
        System { rig: started(plugged), ports, exchanged: 0 }
    }

    fn happens(&mut self, happens: Happens) {
        let ports = &mut self.ports;
        self.rig.sim.with_device::<SimEl6224, _>(MASTER, |master| match happens {
            Happens::Measures(port, measures) => {
                if ports[port].expected {
                    measure(master, PORTS[port].0, measures);
                }
                ports[port].measures = measures;
            }
            Happens::Unplug(port) => {
                master.unplug(PORTS[port].0);
                ports[port].plugged = false;
            }
            Happens::Plug(port) => {
                master.plug(PORTS[port].0);
                ports[port].plugged = true;
            }
            Happens::Reports(port, bits) => {
                master.report(PORTS[port].0, bits);
                ports[port].diagnostics = bits;
            }
            Happens::Control(..) => {}
        });
    }

    /// One period, after which every signal of every port reads as its table says.
    fn period(&mut self, exchange_works: bool, happens: Option<Happens>) -> Result<(), TestCaseError> {
        self.rig.sim.set_failing(!exchange_works);
        let period = self.rig.state.as_ref().map_or(1, |state| state.period + 1);
        if exchange_works {
            self.exchanged = period;
            self.ports.iter_mut().for_each(|port| port.exchange(period));
        }
        // Taken after the period's exchange: the next one carries it to the sensor.
        if let Some(Happens::Control(port, off)) = happens {
            self.rig.send(&format!("{}.CSC", PORTS[port].1), Value::Boolean(off));
            self.ports[port].switched_off = off;
        }
        let allocations = self.rig.step_counting_allocations();
        prop_assert_eq!(allocations, 0, "allocations in period {}", period);
        for (port, (number, signal)) in self.ports.iter().zip(PORTS) {
            for (part, value, fresh_at) in port.reads(number == LASER, self.exchanged, period) {
                let read = self.rig.reading(&format!("{signal}{part}"));
                prop_assert_eq!(read.fresh_at, fresh_at, "{}{} is fresh of, in period {}", signal, part, period);
                if let Some(value) = value {
                    prop_assert_eq!(read.value, value, "{}{} in period {}", signal, part, period);
                }
            }
        }
        Ok(())
    }
}

proptest! {
    #[test]
    fn every_signal_of_a_port_reads_what_its_sensor_sent_last_and_no_measurement_out_of_operation(
        plugged in plugged(),
        history in history(),
    ) {
        let mut system = System::started(plugged);
        system.period(true, None)?;
        for (failing, happens) in history {
            for _ in 0..failing {
                system.period(false, None)?;
            }
            system.happens(happens);
            system.period(true, Some(happens))?;
        }
    }
}

#[test]
fn whoever_debugs_a_start_sees_what_each_device_is_told() {
    let log = ReadLog::start();
    let _ports = started([Plugged::Expected; PORTS.len()]);
    let told: Vec<_> = log.lines().into_iter().filter(|line| line.level == Level::DEBUG).collect();
    // Of the port settings the vendor that is expected on the laser's port.
    let of_the_laser = told.iter().find(|line| line.field("message").unwrap().contains("0x8000:05")).expect("written");
    assert_eq!(of_the_laser.field("position"), Some(MASTER.to_string().as_str()));
    let vendor = format!("{:02X?}", ILR1040.vendor_id.to_le_bytes());
    assert!(of_the_laser.field("message").unwrap().ends_with(&vendor), "{of_the_laser:?}");
}
