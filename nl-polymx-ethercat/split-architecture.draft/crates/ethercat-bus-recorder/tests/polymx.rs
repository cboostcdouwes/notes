//! The recorder on the simulated ring of the PolyMX machine.

use ethercat_bus_recorder::{
    Call, Difference, Kind, Recording, Step, Trace, TraceHandle, Until, compare, polymx,
};
use ethercat_devices_beckhoff::SimEk1960;
use ethercat_port::{AxisCommand, Command, Event, Port, Reading, TargetId, Value, bus_target};
use ethercat_realtime::{
    Bus, Cycle, Identity, RealtimeConfig, SimBus, SimDevice, SimHandle, StartError, Started,
    WakeUp, build,
};
use ethercat_testkit::{CountingAllocator, count_allocations};
use polymx_machine::{SLED, families};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

const CONFIG: &str = polymx_machine::CONFIG_OF_0_0_5;
/// The 0.0.5 server's files, in the order the tool takes them.
const FILES: [&str; 3] = ["machine.toml", "axis.toml", "light-lift.toml"];

fn files() -> [PathBuf; 3] {
    FILES.map(|name| Path::new(CONFIG).join(name))
}

/// The machine built on its simulated ring, with the bus `wrap` makes of the ring's and the
/// ring as `alter` leaves it.
fn built<B: Bus>(
    alter: impl FnOnce(&mut Vec<Box<dyn SimDevice>>),
    wrap: impl FnOnce(SimBus) -> B,
) -> (Result<Started<B>, StartError>, SimHandle) {
    let [machine, axis, light_lift] = files();
    let (config, machine) = polymx::load(&machine, &axis, &light_lift).unwrap();
    let mut ring = families().simulated_ring(&machine).unwrap();
    alter(&mut ring);
    let (bus, sim) = SimBus::with_ring(ring, config.period());
    (build(config, wrap(bus), &RealtimeConfig::default()), sim)
}

/// A start through the wrapper and, when it gets to OP, `periods` periods.
struct Recorded {
    trace: Trace,
    error: Option<StartError>,
    sim: SimHandle,
}

fn recorded(
    until: Until,
    periods: usize,
    alter: impl FnOnce(&mut Vec<Box<dyn SimDevice>>),
) -> Recorded {
    let mut handle = None;
    let (started, sim) = built(alter, |bus| {
        let (bus, trace) = Recording::new(bus, until, periods);
        handle = Some(trace);
        bus
    });
    let handle: TraceHandle = handle.expect("the bus was wrapped");
    let error = match started {
        Ok(Started { mut cycle, .. }) => {
            (0..periods).for_each(|_| cycle.step(WakeUp::ON_TIME));
            None
        }
        Err(error) => Some(error),
    };
    Recorded {
        trace: handle.trace(),
        error,
        sim,
    }
}

fn unaltered(_: &mut Vec<Box<dyn SimDevice>>) {}

fn count(trace: &Trace, wanted: impl Fn(&Call) -> bool) -> usize {
    trace
        .records
        .iter()
        .filter(|record| wanted(&record.call))
        .count()
}

const PERIODS: usize = 20;

#[test]
fn two_recordings_of_the_same_start_compare_equal() {
    let first = recorded(Until::Op, PERIODS, unaltered).trace;
    let second = recorded(Until::Op, PERIODS, unaltered).trace;
    assert_eq!(compare(&first, &second).differences, []);

    // The recording holds a start and its exchanges, not nothing twice.
    assert_eq!(first.exchanges(), PERIODS);
    for step in [Step::MapProcessData, Step::SafeOp, Step::Op] {
        let passed = |call: &Call| {
            *call
                == Call::Step {
                    step,
                    result: Ok(()),
                }
        };
        assert_eq!(count(&first, passed), 1, "{step:?}");
    }
    for kind in [
        |call: &Call| matches!(call, Call::Identity(_)),
        |call: &Call| matches!(call, Call::SdoRead { .. }),
        |call: &Call| matches!(call, Call::SdoWrite { .. }),
        |call: &Call| matches!(call, Call::RegisterWrite { .. }),
        |call: &Call| matches!(call, Call::ImageSizes { .. }),
        |call: &Call| matches!(call, Call::Inputs(image) if !image.is_empty()),
        |call: &Call| matches!(call, Call::Outputs(image) if !image.is_empty()),
    ] {
        assert_ne!(count(&first, kind), 0);
    }
}

/// A simulated device that answers one object with other bytes.
struct Altered {
    device: Box<dyn SimDevice>,
    object: (u16, u8),
    answer: Vec<u8>,
}

impl SimDevice for Altered {
    fn identity(&self) -> Identity {
        self.device.identity()
    }

    fn image_sizes(&self) -> (usize, usize) {
        self.device.image_sizes()
    }

    fn sdo_read(&mut self, index: u16, sub: u8) -> Result<Vec<u8>, u32> {
        let answer = self.device.sdo_read(index, sub)?;
        Ok(match (index, sub) == self.object {
            true => self.answer.clone(),
            false => answer,
        })
    }

    fn sdo_write(&mut self, index: u16, sub: u8, data: &[u8]) -> Result<(), u32> {
        self.device.sdo_write(index, sub, data)
    }

    fn register_write(&mut self, address: u16, data: &[u8]) {
        self.device.register_write(address, data)
    }

    fn enter_safe_op(&mut self) -> Result<(), String> {
        self.device.enter_safe_op()
    }

    fn exchange(&mut self, outputs: &[u8], inputs: &mut [u8], period: Duration) {
        self.device.exchange(outputs, inputs, period)
    }
}

#[test]
fn a_device_that_answers_one_object_differently_is_exactly_one_difference_naming_position_and_object()
 {
    // The servo amplifier's Quick Stop option, which its driver reads back once and whose
    // value changes no later call.
    let (model, index, sub) = ("ECOMODUL", 0x605A, 0);
    let answer = vec![0x7f, 0x00];
    let mut position = None;
    let alter = |ring: &mut Vec<Box<dyn SimDevice>>| {
        let at = ring
            .iter()
            .position(|device| device.identity().name == model);
        let at = at.expect("the machine has the device");
        let altered = Altered {
            device: ring.remove(at),
            object: (index, sub),
            answer: answer.clone(),
        };
        ring.insert(at, Box::new(altered));
        position = Some(at as u16);
    };
    let altered = recorded(Until::Op, PERIODS, alter).trace;
    let plain = recorded(Until::Op, PERIODS, unaltered).trace;

    let differences = compare(&plain, &altered).differences;
    let [
        Difference {
            position: at,
            device,
            kind: Kind::Answer { a, b },
        },
    ] = &differences[..]
    else {
        panic!("{differences:?}");
    };
    assert_eq!((*at, device.as_deref()), (position, Some(model)));
    let altered = Call::SdoRead {
        index,
        sub,
        result: Ok(answer),
    };
    assert_eq!(*b, altered);
    assert!(matches!(a, Call::SdoRead { index: i, sub: s, .. } if (*i, *s) == (index, sub)));
    assert_ne!(*a, altered);
}

#[test]
fn until_pre_op_the_start_ends_before_safe_op_and_no_exchange_is_recorded() {
    let Recorded { trace, error, sim } = recorded(Until::PreOp, PERIODS, unaltered);
    assert!(matches!(error, Some(StartError::Bus(_))), "{error:?}");

    // The start-up of every device up to the refusal is there, and the refusal ends it.
    let whole = recorded(Until::Op, 0, unaltered).trace;
    let mapping = |trace: &Trace| {
        let mapped = |call: &Call| matches!(call, Call::Step { .. } | Call::Refused(_));
        let at = trace.records.iter().position(|record| mapped(&record.call));
        at.expect("the start gets to the process-data mapping")
    };
    assert_eq!(
        trace.records[..mapping(&trace)],
        whole.records[..mapping(&whole)]
    );
    assert_eq!(trace.records.len(), mapping(&trace) + 1);
    assert_eq!(
        trace.records[mapping(&trace)].call,
        Call::Refused(Step::MapProcessData)
    );

    assert_eq!(trace.exchanges(), 0);
    assert_eq!(sim.exchanges(), 0);
}

#[test]
fn a_recording_of_the_machine_written_to_text_and_read_back_is_equal() {
    let trace = recorded(Until::Op, PERIODS, unaltered).trace;
    let text = trace.to_string();
    assert_eq!(text.lines().count(), trace.records.len());
    assert_eq!(text.parse::<Trace>(), Ok(trace));
}

/// The ring position of the device carrying `signal`.
fn position(port: &Port, signal: &str) -> u16 {
    let target = port
        .description
        .target(signal)
        .expect("the machine has the signal");
    let device = port.description.targets[usize::from(target)].device;
    device.expect("a device carries the signal")
}

/// A scenario with a command, a field input and failed exchanges. Returns everything the port
/// publishes in every period that doesn't depend on the clock.
fn scenario<B: Bus>(cycle: &mut Cycle<B>, port: &mut Port, sim: &SimHandle) -> Vec<Published> {
    let safety = position(port, "SafetyActive");
    let sled = port
        .description
        .target(SLED)
        .expect("the machine has the sled");
    // What a time reads depends on the clock: every target in the unit of the cycle's own is one.
    let targets = &port.description.targets;
    let time = port.description.target(bus_target::CYCLE_TIME).expect("every machine has it");
    let unit = targets[usize::from(time)].unit.as_ref();
    let timed = (0..).zip(targets).filter(|(_, target)| target.unit.is_some() && target.unit.as_ref() == unit);
    let timed: Vec<TargetId> = timed.map(|(target, _)| target).collect();
    assert!(timed.contains(&time));
    let mut published = Vec::new();
    for period in 0..400 {
        match period {
            3 => sim.with_device::<SimEk1960, _>(safety, |safety| safety.set_input(0, true)),
            6 => {
                let home = Command {
                    id: 1,
                    target: sled,
                    value: Value::AxisCommand(AxisCommand::Home),
                };
                port.commands.submit(home).expect("the queue has room");
            }
            200 => sim.set_failing(true),
            210 => sim.set_failing(false),
            _ => {}
        }
        cycle.step(WakeUp::ON_TIME);
        let update = port.updates.wait().expect("the cycle is running");
        let all = update.state.readings.iter().zip(0..);
        let readings = all.filter(|(_, target)| !timed.contains(target)).map(|(reading, _)| *reading).collect();
        let of_the_clock = |event: &Event| matches!(event, Event::Changed { target, .. } if timed.contains(target));
        published.push(Published {
            readings,
            events: update.events.filter(|event| !of_the_clock(event)).collect(),
        });
    }
    published
}

#[derive(Debug, PartialEq)]
struct Published {
    readings: Vec<Reading>,
    events: Vec<Event>,
}

#[test]
fn the_cycle_publishes_the_same_through_the_wrapper_as_on_the_plain_bus() {
    let (plain, plain_sim) = built(unaltered, |bus| bus);
    let Started {
        mut cycle,
        mut port,
        ..
    } = plain.unwrap();
    let plain_targets = port.description.targets.clone();
    let on_plain = scenario(&mut cycle, &mut port, &plain_sim);

    let (wrapped, wrapped_sim) = built(unaltered, |bus| Recording::new(bus, Until::Op, 300).0);
    let Started {
        mut cycle,
        mut port,
        ..
    } = wrapped.unwrap();
    let through_wrapper = scenario(&mut cycle, &mut port, &wrapped_sim);

    assert_eq!(port.description.targets, plain_targets);
    assert!(through_wrapper == on_plain);
    // The scenario moved the machine: the comparison is not of two idle rings.
    let outcome = |event: &Event| matches!(event, Event::Outcome { .. });
    let changed = |event: &Event| matches!(event, Event::Changed { .. });
    let events = || on_plain.iter().flat_map(|published| &published.events);
    assert!(events().any(outcome) && events().any(changed));
    let failed = port.description.target(bus_target::EXCHANGE_FAILED).unwrap();
    let failed = |event: &Event| matches!(event, Event::Changed { target, .. } if *target == failed);
    assert!(events().any(failed));
}

#[test]
fn recording_a_period_does_not_allocate() {
    let periods = 50;
    let mut handle = None;
    let (started, _sim) = built(unaltered, |bus| {
        let (bus, trace) = Recording::new(bus, Until::Op, periods);
        handle = Some(trace);
        bus
    });
    let Started { mut cycle, .. } = started.unwrap();
    // Past the recorded exchanges too, where the wrapper only passes the calls on.
    let allocations: u64 = (0..2 * periods)
        .map(|_| count_allocations(|| cycle.step(WakeUp::ON_TIME)))
        .sum();
    assert_eq!(allocations, 0);
    assert_eq!(
        handle.expect("the bus was wrapped").trace().exchanges(),
        periods
    );
}

// -- the binary --

fn tool(arguments: &[&Path]) -> Option<i32> {
    let tool = std::process::Command::new(env!("CARGO_BIN_EXE_ethercat-bus-recorder"))
        .args(arguments)
        .output()
        .expect("the tool runs");
    tool.status.code()
}

/// A file of this name in the directory cargo gives the tests.
fn scratch(name: &str) -> PathBuf {
    Path::new(env!("CARGO_TARGET_TMPDIR")).join(name)
}

/// Records the simulated ring with the tool, as `mode` says how far, into a file of this name.
fn record(name: &str, mode: &[&str]) -> PathBuf {
    let out = scratch(name);
    let files = files();
    let mut arguments: Vec<&Path> = ["record", "--sim", "--out"].map(Path::new).to_vec();
    arguments.push(&out);
    arguments.extend(mode.iter().map(Path::new));
    arguments.extend(files.iter().map(PathBuf::as_path));
    assert_eq!(tool(&arguments), Some(0));
    out
}

#[test]
fn record_writes_a_recording_of_the_start_and_of_the_exchanges_asked_for() {
    let out = record("record.txt", &["--until", "op", "--periods", "3"]);
    let trace: Trace = std::fs::read_to_string(out).unwrap().parse().unwrap();
    assert_eq!(trace.exchanges(), 3);
    let start = &trace.records[..trace.records.len() - count(&trace, cyclic)];
    assert_eq!(start, recorded(Until::Op, 0, unaltered).trace.records);
}

fn cyclic(call: &Call) -> bool {
    matches!(call, Call::Exchange(_) | Call::Inputs(_) | Call::Outputs(_))
}

#[test]
fn record_ends_the_start_in_pre_op_unless_asked_for_op() {
    let out = record("pre-op.txt", &[]);
    let trace: Trace = std::fs::read_to_string(out).unwrap().parse().unwrap();
    assert_eq!(trace, recorded(Until::PreOp, 0, unaltered).trace);
}

#[test]
fn record_refuses_a_simulated_and_a_real_ring_at_once() {
    let out = scratch("both-rings.txt");
    let files = files();
    let mut arguments: Vec<&Path> = ["record", "--interface", "none0", "--sim", "--out"]
        .map(Path::new)
        .to_vec();
    arguments.push(&out);
    arguments.extend(files.iter().map(PathBuf::as_path));
    let code = tool(&arguments);
    assert!(matches!(code, Some(code) if code != 0), "{code:?}");
    assert!(!out.exists());
}

#[test]
fn compare_exits_with_zero_for_equal_recordings_and_with_another_code_for_different_ones() {
    let mode = ["--until", "op", "--periods", "3"];
    let (a, b) = (record("a.txt", &mode), record("b.txt", &mode));
    assert_eq!(tool(&[Path::new("compare"), &a, &b]), Some(0));

    let mut trace: Trace = std::fs::read_to_string(&a).unwrap().parse().unwrap();
    trace.records.remove(trace.records.len() / 2);
    let different = scratch("different.txt");
    std::fs::write(&different, trace.to_string()).unwrap();
    let code = tool(&[Path::new("compare"), &a, &different]);
    assert!(matches!(code, Some(code) if code != 0), "{code:?}");
}

#[test]
fn a_file_that_is_not_a_recording_fails_with_a_code_of_its_own() {
    let a = record("readable.txt", &[]);
    let garbled = scratch("garbled.txt");
    std::fs::write(&garbled, "not a recording\n").unwrap();
    let different = scratch("shorter.txt");
    std::fs::write(&different, "").unwrap();

    let failed = tool(&[Path::new("compare"), &a, &garbled]);
    let differs = tool(&[Path::new("compare"), &a, &different]);
    assert!(matches!(failed, Some(code) if code != 0), "{failed:?}");
    assert_ne!(failed, differs);
    assert_eq!(
        tool(&[Path::new("compare"), &a, &scratch("missing.txt")]),
        failed
    );
}
