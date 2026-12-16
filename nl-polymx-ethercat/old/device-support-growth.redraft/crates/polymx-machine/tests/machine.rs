//! The whole machine on a simulated ring: every device model behind the device interface, the
//! machine file translated from the 0.0.5 server's own files.

use ethercat_devices_beckhoff::{SimEk1960, SimEl6224, SimIoLinkSensor, SimTerminal};
use ethercat_devices_jat::SimEcomodul;
use ethercat_devices_ls::SimIx7nh;
use ethercat_devices_micro_epsilon::SimIlr1040;
use ethercat_port::{
    AxisCommand, AxisReading, AxisState, BlockStatus, Outcome, Reason, TargetKind, Value,
};
use ethercat_realtime::{
    Actions, Axis, Binder, Input, Machine, Parts, Rule, RuleKind, SimDevice, StartError, View,
};
use ethercat_testkit::{CountingAllocator, Rig};
use polymx_machine::{LIGHTS, SLED, at_stop, distance, translate};
use serde::Deserialize;

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

const CONFIG: &str = "/home/cboost/Cboost/PolyMX-QC/nl-polymx-ethercat/config";
/// 0.0.5's bus period.
const PERIOD_US: u64 = 10_000;

/// Stops the axis in every period that doesn't read the input high.
struct InputStopsAxis {
    input: Input,
    axis: Axis,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InputStopsAxisConfig {
    input: String,
    axis: String,
}

impl RuleKind for InputStopsAxis {
    const KIND: &'static str = "input_stops_axis";
    type Config = InputStopsAxisConfig;

    fn bind(config: Self::Config, binder: &mut Binder) -> Result<Self, String> {
        Ok(InputStopsAxis {
            input: binder.input(&config.input)?,
            axis: binder.axis(&config.axis)?,
        })
    }
}

impl Rule for InputStopsAxis {
    fn evaluate(&mut self, view: &View, actions: &mut Actions) {
        if view.input(self.input) != Some(true) {
            actions.stop(self.axis);
        }
    }
}

fn parts() -> Parts {
    polymx_machine::parts().rule::<InputStopsAxis>()
}

/// The machine's hardware, simulated: one device per ring position the machine file declares.
fn ring(machine: &str) -> Vec<Box<dyn SimDevice>> {
    let machine = Machine::parse(machine).unwrap();
    machine
        .devices
        .iter()
        .map(|device| -> Box<dyn SimDevice> {
            match device.model.as_str() {
                "iX7NH" => Box::new(SimIx7nh::new()),
                "ECOMODUL" => Box::new(SimEcomodul::new()),
                "EK1960-0000" => Box::new(SimEk1960::new()),
                "EL6224" => {
                    let sensors = device.config["sensors"].as_integer().unwrap();
                    Box::new(SimEl6224::new(
                        (0..sensors)
                            .map(|_| Box::new(SimIlr1040::new()) as Box<dyn SimIoLinkSensor>)
                            .collect(),
                    ))
                }
                terminal => Box::new(SimTerminal::new(terminal)),
            }
        })
        .collect()
}

/// The name of the safety controller's stop condition.
fn stop(rig: &Rig) -> String {
    let safety = position(rig, "SafetyActive");
    let targets = &rig.port.description.targets;
    let stop = targets
        .iter()
        .find(|target| target.device == Some(safety) && target.name.ends_with(".stop"));
    stop.expect("the safety controller declares a stop condition")
        .name
        .clone()
}

fn read(name: &str) -> String {
    std::fs::read_to_string(format!("{CONFIG}/{name}")).unwrap()
}

/// The machine file, from the 0.0.5 server's files as they are now.
fn machine_file() -> String {
    translate(
        &read("machine.toml"),
        &read("axis.toml"),
        &read("light-lift.toml"),
        PERIOD_US,
    )
    .unwrap()
    .machine
}

/// The machine file with the safety controller's run bit stopping the sled.
fn guarded() -> String {
    format!(
        "{}\n[rule.SafetyStopsSled]\nkind = \"input_stops_axis\"\ninput = \"SafetyActive\"\naxis = \"{SLED}\"\n",
        machine_file()
    )
}

/// The ring position of the device carrying `signal`.
fn position(rig: &Rig, signal: &str) -> u16 {
    let target = rig.port.description.target(signal).unwrap();
    rig.port.description.targets[usize::from(target)]
        .device
        .unwrap()
}

fn started(machine: &str) -> Rig {
    let mut rig = Rig::new(machine, ring(machine), &parts());
    let safety = position(&rig, "SafetyActive");
    rig.sim
        .with_device::<SimEk1960, _>(safety, |safety| safety.set_input(0, true));
    rig.steps(3);
    rig
}

fn axis(rig: &Rig, name: &str) -> AxisReading {
    match rig.reading(name).value {
        Value::Axis(reading) => reading,
        other => panic!("{name} reads {other:?}"),
    }
}

fn command(rig: &mut Rig, name: &str, command: AxisCommand) -> Option<Outcome> {
    rig.command(name, Value::AxisCommand(command))
}

fn home_sled(rig: &mut Rig) {
    assert_eq!(command(rig, SLED, AxisCommand::Home), Some(Outcome::Applied));
    rig.step_until("the sled is homed", 300, |rig| {
        axis(rig, SLED).state == AxisState::Idle
    });
}

fn sled_to(position: i32) -> AxisCommand {
    AxisCommand::MoveTo {
        position,
        speed: Some(200),
        acceleration: Some(1000),
    }
}

fn light_to(position: i32) -> AxisCommand {
    AxisCommand::MoveTo {
        position,
        speed: None,
        acceleration: None,
    }
}

#[test]
fn the_translated_machine_file_loads_and_names_every_signal_of_the_0_0_5_file() {
    let source: toml::Table = read("machine.toml").parse().unwrap();
    let machine = Machine::parse(&machine_file()).unwrap();
    for section in ["input", "output", "analog"] {
        for name in source[section].as_table().unwrap().keys() {
            assert!(
                machine.signals.iter().any(|signal| signal.name == *name),
                "{name}"
            );
        }
    }
    let subdevices = source["subdevice"].as_array().unwrap().len();
    // 0.0.5 leaves the coupler undeclared.
    assert_eq!(machine.devices.len(), subdevices + 1);
}

#[test]
fn every_device_of_the_machine_starts_and_every_live_reading_is_carried_by_the_exchange() {
    let rig = started(&machine_file());
    let description = &rig.port.description;
    assert!(description.ring_mismatches.is_empty());
    let period = rig.state.as_ref().unwrap().period;
    for target in &description.targets {
        if target.device.is_none() || target.name.ends_with("_AtStop") {
            continue;
        }
        assert_eq!(
            rig.reading(&target.name).fresh_at,
            Some(period),
            "{}",
            target.name
        );
    }
    for kind in [
        TargetKind::DigitalIn,
        TargetKind::DigitalOut,
        TargetKind::AnalogOut,
        TargetKind::Axis,
        TargetKind::Measurement,
        TargetKind::SafetyBlock,
    ] {
        assert!(
            description.targets.iter().any(|target| target.kind == kind),
            "{kind:?}"
        );
    }
}

#[test]
fn the_sled_the_lights_the_sensors_and_the_outputs_work_in_one_ring() {
    let mut rig = started(&machine_file());
    home_sled(&mut rig);
    assert_eq!(command(&mut rig, SLED, sled_to(300)), Some(Outcome::Applied));

    for light in LIGHTS {
        assert_eq!(command(&mut rig, light, AxisCommand::Enable), Some(Outcome::Applied));
    }
    rig.step_until("both lights are powered", 50, |rig| {
        LIGHTS.iter().all(|light| axis(rig, light).state != AxisState::Disabled)
    });
    for light in LIGHTS {
        assert_eq!(command(&mut rig, light, AxisCommand::Home), Some(Outcome::Applied));
    }
    rig.step_until("both lights are homed", 400, |rig| {
        LIGHTS.iter().all(|light| axis(rig, light).state == AxisState::Idle)
    });
    // Two commands in one period: both lights start in the same exchange.
    let moves: Vec<_> = LIGHTS
        .iter()
        .map(|light| rig.send(light, Value::AxisCommand(light_to(-80_000))))
        .collect();
    rig.steps(2);
    for id in moves {
        assert_eq!(rig.outcome(id), Some(Outcome::Applied));
    }

    let master = position(&rig, &distance(1));
    rig.sim.with_device::<SimEl6224, _>(master, |master| {
        master.sensor::<SimIlr1040>(1).distance = -4321
    });
    assert_eq!(rig.command("FlipperUp", Value::Digital(true)), Some(Outcome::Applied));
    let refused = rig.command("FlipperDown", Value::Digital(true));
    assert!(
        matches!(refused, Some(Outcome::Rejected(Reason::Rule { .. }))),
        "{refused:?}"
    );

    rig.step_until("every move ends", 2000, |rig| {
        axis(rig, SLED).state == AxisState::Idle
            && LIGHTS.iter().all(|light| axis(rig, light).state == AxisState::Idle)
    });
    assert_eq!(axis(&rig, SLED).position, 300);
    for light in LIGHTS {
        assert_eq!(axis(&rig, light).position, -80_000);
    }
    match rig.reading(&distance(1)).value {
        Value::Measurement(Some(measurement)) => assert_eq!(measurement.value, -4321),
        other => panic!("the sensor reads {other:?}"),
    }
}

#[test]
fn a_falling_safety_run_bit_stops_the_sled_and_latches_the_blocks_in_the_same_period() {
    let mut rig = started(&guarded());
    let safety = position(&rig, "SafetyActive");
    home_sled(&mut rig);
    command(&mut rig, SLED, sled_to(600));
    rig.step_until("the sled picks up speed", 300, |rig| axis(rig, SLED).speed >= 100);

    let block = "FB_Door";
    rig.sim.with_device::<SimEk1960, _>(safety, |safety| {
        // The door block's entry, as the machine file's `[safety]` table gives it.
        safety.set_block(0x15, 2, 0x0001);
        safety.set_input(0, false);
    });
    rig.step();
    let latched_in = rig.state.as_ref().unwrap().period;
    assert_eq!(
        rig.reading(&at_stop(block)).value,
        Value::SafetyBlock(BlockStatus { state: 2, diag: 0x0001 })
    );
    assert_eq!(rig.edges(&stop(&rig)), (1, 0));
    // The image built in the period the bit fell already carries the sled's Halt.
    rig.step();
    assert_eq!(rig.state.as_ref().unwrap().period, latched_in + 1);
    let sled = position(&rig, SLED);
    let image = rig.sim.outputs(sled);
    assert_ne!(u16::from_le_bytes([image[0], image[1]]) & (1 << 8), 0);

    rig.step_until("the sled stands", 300, |rig| axis(rig, SLED).speed == 0);
    let stopped_at = rig.sim.with_device::<SimIx7nh, _>(sled, |drive| drive.position_uu());
    rig.sim
        .with_device::<SimEk1960, _>(safety, |safety| safety.set_input(0, true));
    rig.steps(200);
    assert_eq!(
        rig.sim.with_device::<SimIx7nh, _>(sled, |drive| drive.position_uu()),
        stopped_at
    );
}

#[test]
fn a_signal_moved_to_another_channel_needs_only_the_machine_file() {
    let rewired = machine_file().replace(
        "[signal.Start]\ndevice = 1\nchannel = 0",
        "[signal.Start]\ndevice = 2\nchannel = 3",
    );
    assert_ne!(rewired, machine_file());
    let mut rig = started(&rewired);
    rig.sim
        .with_device::<SimTerminal, _>(2, |terminal| terminal.set_input(3, true));
    rig.step();
    assert_eq!(rig.reading("Start").value, Value::Digital(true));
}

#[test]
fn a_device_table_its_model_refuses_stops_the_start_before_the_bus_is_touched() {
    let broken = machine_file().replace("sensors = 3", "sensors = 9");
    assert_ne!(broken, machine_file());
    let error = Rig::start(&broken, ring(&broken), &parts()).err();
    assert!(matches!(error, Some(StartError::Config(_))), "{error:?}");
}

// -- invariant, not a behaviour: a period of the whole ring doesn't allocate --

#[test]
fn periods_of_the_whole_ring_at_work_dont_allocate() {
    let mut rig = started(&guarded());
    let safety = position(&rig, "SafetyActive");
    let mut allocations = 0;
    let started_at = std::time::Instant::now();
    let periods = 900;
    for period in 0..periods {
        match period {
            0 => {
                rig.send(SLED, Value::AxisCommand(AxisCommand::Home));
                for light in LIGHTS {
                    rig.send(light, Value::AxisCommand(AxisCommand::Enable));
                }
            }
            60 => {
                for light in LIGHTS {
                    rig.send(light, Value::AxisCommand(AxisCommand::Home));
                }
            }
            300 => {
                rig.send(SLED, Value::AxisCommand(sled_to(400)));
                for light in LIGHTS {
                    rig.send(light, Value::AxisCommand(light_to(-40_000)));
                }
            }
            500 => rig
                .sim
                .with_device::<SimEk1960, _>(safety, |safety| safety.set_input(0, false)),
            600 => rig
                .sim
                .with_device::<SimEk1960, _>(safety, |safety| safety.set_input(0, true)),
            _ => {}
        }
        rig.send("Green", Value::Digital(period % 2 == 0));
        rig.sim.set_failing(period % 211 == 210);
        allocations += rig.step_counting_allocations();
    }
    eprintln!(
        "mean period of the whole ring, simulated bus included: {:?}",
        started_at.elapsed() / periods
    );
    assert_eq!(allocations, 0);
    assert_eq!(rig.edges(&stop(&rig)), (1, 1));
    let applied = rig
        .outcomes
        .values()
        .filter(|(outcome, _)| *outcome == Outcome::Applied)
        .count();
    assert!(applied > 800, "{applied}");
}
