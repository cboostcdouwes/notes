//! The whole machine on a simulated ring: every device model behind the device interface, the
//! machine file translated from the 0.0.5 server's own files.

use ethercat_devices_beckhoff::{SimEk1960, SimEl6224, SimTerminal, Terminals};
use ethercat_devices_axis::ecomodul::SimEcomodul;
use ethercat_devices_axis::ix7nh::SimIx7nh;
use ethercat_devices_iolink::SimIlr1040;
use ethercat_frontend::{Client, ClientLimits, Clients, Message, NotGiven};
use ethercat_port::axis_part::{MOVE_ACCELERATION, MOVE_SPEED, POSITION, SAFE_TORQUE_OFF};
use ethercat_port::bus_target::IN_CONTROL;
use ethercat_port::{
    AxisCommand, AxisRefusal, AxisState, BlockStatus, Limits, NotReached, Outcome, Quantity,
    Reason, TargetId, TargetInfo, TargetKind, Value,
};
use ethercat_machine_file::Machine;
use ethercat_realtime::functions::utility::PROTECTION_BYPASSED;
use ethercat_realtime::{
    AxisReading, Config, CycleThread, OUTPUTS_LET_GO_AFTER, RealtimeConfig, Refusal, Scale, SequenceIo, SimBus, SimDevice,
    SimHandle, StartError,
};
use ethercat_testkit::{CountingAllocator, Rig, wait_until_in_control};
use std::num::{NonZeroI32, NonZeroU32};
use polymx_machine::{
    LIGHT_LIFT, LIGHTS, LIGHTS_DISABLE_WHILE_MOVING, LIGHTS_FEATURES, LIGHTS_MOVE_ACCELERATION_UM_S2, PERIOD_US, SLED,
    SLED_CLEAR_OF_THE_STOPPERS_MM, SLED_FEATURES,
    SLED_FLIPPER_PROTECTION, SLED_PROFILE,
    SLED_VACUUM_INTERLOCK, SUPERVISION, Translated, at_stop,
    distance, distance_quality, families, function_block_types, light_lift, translate,
};

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

const CONFIG: &str = polymx_machine::CONFIG_OF_0_0_5;

/// The simulated ring of a machine file.
fn ring(machine: &str) -> Vec<Box<dyn SimDevice>> {
    families().simulated_ring(&Machine::parse(machine).unwrap()).unwrap()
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

/// The copy of the 0.0.5 server's files, translated.
fn translated() -> Translated {
    translate(
        &read("machine.toml"),
        &read("axis.toml"),
        &read("light-lift.toml"),
        PERIOD_US,
    )
    .unwrap()
}

fn machine_file() -> String {
    translated().machine
}

/// The configuration of a machine file, with the function blocks the file names.
fn without_a_client(machine: &str) -> Config {
    let file = Machine::parse(machine).expect("the machine file loads");
    let mut config = file.config(&polymx_machine::families());
    file.function_blocks(&mut config, &function_block_types());
    config
}

/// The level a client toggles for the machine's fallback block, and the block's own level.
fn heartbeat() -> String {
    format!("{SUPERVISION}.heartbeat")
}

fn alive() -> String {
    format!("{SUPERVISION}.alive")
}

const CLIENT_THAT_IS_THERE: &str = "ClientThatIsThere";

/// The same, with a client that is there for as long as the test runs: the heartbeat toggles in
/// every period.
fn config(machine: &str) -> Config {
    let mut config = without_a_client(machine);
    let heartbeat = config.output(&heartbeat());
    config.on_cycle(CLIENT_THAT_IS_THERE, move |io| io.set(heartbeat, !io.read(heartbeat)));
    config
}

/// The machine, as its files describe it.
fn machine() -> Config {
    config(&machine_file())
}

const SAFETY_STOPS_SLED: &str = "SafetyStopsSled";

/// The machine with the safety controller's run bit stopping the sled: a function stops the
/// axis in every period that doesn't read the bit high.
fn guarded() -> Config {
    let mut config = machine();
    let (safety, sled) = (config.input("SafetyActive"), config.axis(SLED));
    config.on_cycle(SAFETY_STOPS_SLED, move |io| {
        if io.read(safety) != Some(true) {
            io.stop(sled);
        }
    });
    config
}

const GREEN: &str = "Green";
const GREEN_FOLLOWS_PALLET: &str = "GreenFollowsPallet";

/// The green lamp is on while a pallet is read at A.
fn green_follows_pallet(config: &mut Config) {
    let (pallet, green) = (config.input("PalletAtA"), config.output("Green"));
    config.on_cycle(GREEN_FOLLOWS_PALLET, move |io| {
        io.set(green, io.read(pallet) == Some(true));
    });
}

const FLIPPER_HOLD: &str = "FlipperHold";

/// A signal a client sets to keep every client from moving the flipper.
fn flipper_hold(config: &mut Config) {
    let moves = [config.target("FlipperUp"), config.target("FlipperDown")];
    let hold = config.virtual_signal(FLIPPER_HOLD, false).client_writable();
    config.on_command(FLIPPER_HOLD, move |io, command| {
        match io.read(hold) && moves.contains(&command.target) {
            true => Err(Refusal("the flipper is held")),
            false => Ok(()),
        }
    });
}

const EJECTOR: &str = "Ejector";
/// The client's request to eject the next item; true until that item was ejected.
const EJECT: &str = "Eject";
/// The output the ejector's valve is wired to in these tests.
const VALVE: &str = "SledRelease";
/// A distance below this is an item in front of the sensor.
const NEAR: i32 = 50;
/// A quality the second distance sensor is made to report.
const QUALITY: u8 = 2;
/// Periods from the item having passed to the valve opening.
const DELAY: u32 = 5;
/// Periods the valve stays open.
const BLAST: u32 = 3;

/// An ejector: once an item passed the first distance sensor while an eject is requested, the
/// valve opens `DELAY` periods later for `BLAST` periods.
fn ejector(config: &mut Config) {
    let sensor = config.decimal_input(&distance(0));
    let valve = config.output(VALVE);
    let request = config.virtual_signal(EJECT, false).client_writable();
    config.on_command(EJECTOR, move |io, command| {
        let requests = command.target == request.id() && command.value == Value::Digital(true);
        match requests && io.read(request) {
            true => Err(Refusal("an eject is pending")),
            false => Ok(()),
        }
    });
    config.sequence(EJECTOR, async move |io: SequenceIo| {
        loop {
            // An item in front of the sensor, then gone. A distance that is not known is
            // neither.
            io.until(|io| io.read(sensor).is_some_and(|item| item < f64::from(NEAR)))
                .await;
            io.until(|io| io.read(sensor).is_some_and(|item| item >= f64::from(NEAR)))
                .await;
            if !io.read(request) {
                continue;
            }
            io.wait_cycles(DELAY).await;
            io.set(valve, true);
            io.wait_cycles(BLAST).await;
            io.set(valve, false);
            io.set(request, false);
        }
    });
}

/// The ring position of the device carrying `signal`.
fn position(rig: &Rig, signal: &str) -> u16 {
    let target = rig.port.description.target(signal).unwrap();
    rig.port.description.targets[usize::from(target)]
        .device
        .unwrap()
}

/// Sets the input that confirms the flipper is up, on its simulated terminal. Nothing in the
/// simulated ring ties it to the flipper's valves.
fn set_flipper_up(rig: &Rig, up: bool) {
    let block = &blocks_of_type("collision_protection")[0].1;
    let confirms = block["confirms_clear"].as_str().unwrap();
    let file: toml::Table = machine_file().parse().unwrap();
    let channel = u8::try_from(file["signal"][confirms]["channel"].as_integer().unwrap()).unwrap();
    rig.sim
        .with_device::<SimTerminal, _>(position(rig, confirms), |terminal| terminal.set_input(channel, up));
}

/// Started, with the safety controller's run input on and the flipper confirmed up.
fn started(config: Config) -> Rig {
    let mut rig = Rig::new(config, ring(&machine_file()));
    let safety = position(&rig, "SafetyActive");
    rig.sim
        .with_device::<SimEk1960, _>(safety, |safety| safety.set_input(0, true));
    set_flipper_up(&rig, true);
    rig.steps(3);
    rig
}

fn axis(rig: &Rig, name: &str) -> AxisReading {
    rig.axis(name)
}

fn command(rig: &mut Rig, name: &str, command: AxisCommand) -> Option<Outcome> {
    rig.command(name, Value::AxisCommand(command))
}

fn home_sled(rig: &mut Rig) {
    assert_eq!(command(rig, SLED, AxisCommand::Enable), Some(Outcome::Applied));
    rig.step_until("the sled is powered", 50, |rig| {
        axis(rig, SLED).state != AxisState::Disabled
    });
    assert_eq!(command(rig, SLED, AxisCommand::Home), Some(Outcome::Applied));
    rig.step_until("the sled is homed", 300, |rig| {
        axis(rig, SLED).state == AxisState::Idle
    });
    // The sled's moves in these tests: 200 mm/s, 1000 mm/s².
    for (part, rate) in [(MOVE_SPEED, 200.0), (MOVE_ACCELERATION, 1000.0)] {
        let written = rig.command(&format!("{SLED}.{part}"), Value::Decimal(Some(rate)));
        assert_eq!(written, Some(Outcome::Applied), "{part}");
    }
}

/// A move of the sled to a position in millimetres.
fn sled_to(position_mm: i32) -> AxisCommand {
    AxisCommand::MoveTo {
        position: position_mm.into(),
        direction: None,
    }
}

/// A height the lights are sent to, in micrometres above their homing reference.
const LIGHT_HEIGHT_UM: i32 = 10_000;

/// A move of a light to a height in micrometres above its homing reference.
fn light_to(height_um: i32) -> AxisCommand {
    AxisCommand::MoveTo {
        position: height_um.into(),
        direction: None,
    }
}

/// A short way into the travel of an axis, in its unit, and the move there.
fn short_way(axis: &str) -> (i32, AxisCommand) {
    match axis {
        SLED => (10, sled_to(10)),
        _ => (LIGHT_HEIGHT_UM, light_to(LIGHT_HEIGHT_UM)),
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

/// A whole number of 0.0.5's files as a count that is above zero.
fn count(number: i64) -> NonZeroU32 {
    NonZeroU32::new(u32::try_from(number).unwrap()).unwrap()
}

/// A whole number of 0.0.5's files as a scale's count of the device's units.
fn of_device(number: i64) -> NonZeroI32 {
    NonZeroI32::new(i32::try_from(number).unwrap()).unwrap()
}

#[test]
fn the_sleds_scale_travel_and_speeds_are_stated_on_its_signal_and_not_given_to_the_drive() {
    let axis: toml::Table = read("axis.toml").parse().unwrap();
    let source = |key: &str| axis[key].as_integer().unwrap();
    let machine = Machine::parse(&machine_file()).unwrap();
    let sled = machine.signals.iter().find(|signal| signal.name == SLED).unwrap();
    let drive = &machine.device(sled.device).unwrap().config;

    let per_mm = source("uu_per_mm");
    assert_eq!(sled.scale, Some(Scale::new(of_device(per_mm), "mm")));
    assert!(!drive.contains_key("uu_per_mm"));
    let highest = |key: &str| Limits { min: None, max: Some(source(key) as f64 / per_mm as f64) };
    assert_eq!(sled.limits_of(Quantity::Speed), Some(highest("speed_max_uu")));
    assert_eq!(sled.limits_of(Quantity::Acceleration), Some(highest("accel_max_uu")));
    assert!(!drive.contains_key("speed_max_uu") && !drive.contains_key("accel_max_uu"));
}

#[test]
fn the_sleds_drive_gets_the_homing_speeds_and_the_position_window_of_the_0_0_5_file_to_the_micrometre() {
    let axis: toml::Table = read("axis.toml").parse().unwrap();
    let uu = |of: &toml::Table, key: &str| of[key].as_integer().unwrap() as f64;
    let homing = axis["homing"].as_table().unwrap();
    let rig = started(machine());
    let of_the_drive = |index, sub| {
        rig.sim
            .with_device::<SimIx7nh, _>(position(&rig, SLED), |drive| f64::from(drive.u32_object(index, sub)))
    };
    let micrometre = uu(&axis, "uu_per_mm") / 1000.0;
    for (stated, told) in [
        (uu(homing, "switch_speed_uu"), of_the_drive(0x6099, 1)),
        (uu(homing, "zero_speed_uu"), of_the_drive(0x6099, 2)),
        (uu(&axis, "pos_window_uu"), of_the_drive(0x6067, 0)),
    ] {
        assert!((stated - told).abs() <= micrometre, "{told}, not {stated}");
    }
}

#[test]
fn the_sled_and_the_lights_offer_moves_and_take_no_speed_or_torque_to_follow() {
    let mut rig = started(machine());
    let of_the_lights = LIGHTS.map(|light| (light, &LIGHTS_FEATURES[..]));
    for (axis, features) in [(SLED, &SLED_FEATURES[..])].into_iter().chain(of_the_lights) {
        let description = &rig.port.description;
        let described = &description.targets[usize::from(description.target(axis).unwrap())];
        assert_eq!(described.features, features, "{axis}");

        let followed = [AxisCommand::Speed { speed: 1.0 }, AxisCommand::Torque { torque: 1.0 }];
        for follow in followed {
            assert!(!features.contains(&follow.feature().unwrap()), "{follow:?}");
            let refused = Some(Outcome::Rejected(Reason::NoSuchCommand));
            assert_eq!(command(&mut rig, axis, follow), refused, "{axis} {follow:?}");
        }
        let (_, there) = short_way(axis);
        assert!(features.contains(&there.feature().unwrap()));
        let moved = command(&mut rig, axis, there);
        assert_ne!(moved, Some(Outcome::Rejected(Reason::NoSuchCommand)), "{axis}");
    }
}

/// The working counter the 0.0.5 server learned on the machine's ring as that of a whole
/// exchange (its log of 2026-12-29: "process-data working counter 21 learned as the complete
/// value").
const WORKING_COUNTER_ON_THE_MACHINE: u16 = 21;

#[test]
fn the_rings_expected_working_counter_is_the_one_seen_on_the_machine() {
    let rig = started(machine());
    assert_eq!(rig.sim.expected_working_counter(), WORKING_COUNTER_ON_THE_MACHINE);
}

#[test]
fn a_lights_height_is_stated_in_micrometres_upwards_on_a_drive_that_counts_downwards() {
    let lift: toml::Table = read("light-lift.toml").parse().unwrap();
    let source = |key: &str| lift[key].as_integer().unwrap();
    let machine = Machine::parse(&machine_file()).unwrap();
    for light in LIGHTS {
        let light = machine.signals.iter().find(|signal| signal.name == light).unwrap();
        // The drive counts downwards where the light goes up.
        let per_revolution = of_device(-source("increments_per_revolution"));
        let scale = Scale::ratio(per_revolution, count(source("um_per_revolution")), "um");
        assert_eq!(light.scale, Some(scale));
        let heights = Limits::between(source("min_above_home_um") as f64, source("max_above_home_um") as f64);
        assert_eq!(light.limits_of(Quantity::Position), Some(heights));
    }
}

#[test]
fn the_lights_home_at_the_acceleration_of_the_0_0_5_file_and_move_at_a_lower_one() {
    let lift: toml::Table = read("light-lift.toml").parse().unwrap();
    let machine = Machine::parse(&machine_file()).unwrap();
    for light in LIGHTS {
        let light = machine.signals.iter().find(|signal| signal.name == light).unwrap();
        let homing = light.setup.as_ref().unwrap().homing.unwrap().acceleration.unwrap();
        assert_eq!(homing, lift["homing"]["acceleration_um_s2"].as_integer().unwrap() as f64);
        let moves = light.limits_of(Quantity::Acceleration).unwrap().max.unwrap();
        assert_eq!(moves, LIGHTS_MOVE_ACCELERATION_UM_S2 as f64);
        assert!(moves < homing);
    }
}

#[test]
fn the_sled_is_not_moved_onto_the_stoppers_its_travel_ends_on_and_leaves_the_one_it_homes_on() {
    let axis_file: toml::Table = read("axis.toml").parse().unwrap();
    let stoppers = [0, axis_file["axis_length_mm"].as_integer().unwrap() as i32];
    let [start, end] = SLED_CLEAR_OF_THE_STOPPERS_MM.map(|mm| mm as i32);
    assert!(stoppers[0] < start && end < stoppers[1]);
    let mut rig = started(machine());
    home_sled(&mut rig);
    assert_eq!(axis(&rig, SLED).position, stoppers[0]);
    for stopper in stoppers {
        let onto_it = command(&mut rig, SLED, sled_to(stopper));
        assert_eq!(onto_it, Some(Outcome::Rejected(Reason::OutOfRange)), "{stopper}");
    }
    for clear in [start, end] {
        assert_eq!(command(&mut rig, SLED, sled_to(clear)), Some(Outcome::Applied), "{clear}");
        rig.step_until("the sled is there", 4000, |rig| {
            axis(rig, SLED).state == AxisState::Idle && axis(rig, SLED).position == clear
        });
    }
}

#[test]
fn a_sled_travel_past_the_end_of_the_axis_is_refused_by_the_translation() {
    let mut axis: toml::Table = read("axis.toml").parse().unwrap();
    let past_the_end = axis["axis_length_mm"].as_integer().unwrap() + 1;
    axis.insert("max_travel_mm".into(), past_the_end.into());
    let result = translate(
        &read("machine.toml"),
        &axis.to_string(),
        &read("light-lift.toml"),
        PERIOD_US,
    );
    assert!(result.is_err());
}

#[test]
fn every_device_of_the_machine_starts_and_every_live_reading_is_carried_by_the_exchange() {
    let rig = started(machine());
    let description = &rig.port.description;
    assert!(description.ring_mismatches.is_empty());
    let period = rig.state.as_ref().unwrap().period;
    // No reading: a block's copy from the last stop before any stop, and whether the torque is
    // kept off on the lights' drive, which does not tell.
    let not_told = LIGHTS.map(|light| format!("{light}.{SAFE_TORQUE_OFF}"));
    for target in &description.targets {
        let no_reading = target.name.ends_with(&at_stop("")) || not_told.contains(&target.name);
        if target.device.is_none() || no_reading {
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
        (TargetKind::Digital, false),
        (TargetKind::Digital, true),
        (TargetKind::Number, true),
        (TargetKind::Axis, true),
        (TargetKind::Decimal, false),
        (TargetKind::SafetyBlock, false),
    ] {
        assert!(
            description.targets.iter().any(|target| (target.kind, target.writable) == kind),
            "{kind:?}"
        );
    }
}

#[test]
fn the_sleds_stroke_with_two_speed_changes_passes_the_stretch_between_them_slowly_without_a_stop() {
    let mut rig = started(machine());
    home_sled(&mut rig);
    // In millimetres and millimetres per second.
    let (fast, slow, slow_from, fast_from, end) = (1000, 480, 120, 950, 1206);
    let decimal = |amount: i32| Value::Decimal(Some(amount.into()));
    let changes = [("at_1", slow_from), ("speed_1", slow), ("at_2", fast_from), ("speed_2", fast)];
    for (signal, amount) in changes {
        rig.send(&format!("{SLED_PROFILE}.{signal}"), decimal(amount));
    }
    rig.send(&format!("{SLED_PROFILE}.count"), Value::Number(2));
    rig.send(&format!("{SLED}.{MOVE_SPEED}"), decimal(fast));
    rig.send(&format!("{SLED}.{MOVE_ACCELERATION}"), decimal(6000));
    assert_eq!(command(&mut rig, SLED, sled_to(end)), Some(Outcome::Applied));

    // By 240 mm the sled has braked to the slow speed, at 6000 mm/s².
    let slowly = 240..fast_from;
    let (mut fastest_between, mut fastest_after, mut slowest) = (0, 0, i32::MAX);
    rig.step_until("the stroke ends", 1000, |rig| {
        let sled = axis(rig, SLED);
        if slowly.contains(&sled.position) {
            fastest_between = fastest_between.max(sled.speed);
        } else if sled.position >= slowly.end {
            fastest_after = fastest_after.max(sled.speed);
        }
        if (100..1100).contains(&sled.position) {
            slowest = slowest.min(sled.speed);
        }
        sled.state != AxisState::Moving
    });
    assert_eq!(axis(&rig, SLED).state, AxisState::Idle);
    assert_eq!(axis(&rig, SLED).position, end);
    assert!(fastest_between <= slow, "{fastest_between}");
    assert!(fastest_after > slow, "{fastest_after}");
    assert!(slowest >= slow - 1, "{slowest}");
    assert_eq!(rig.reading(&format!("{SLED_PROFILE}.failed")).value, Value::Digital(false));
}

#[test]
fn the_sled_the_lights_the_sensors_and_the_outputs_work_in_one_ring() {
    let mut rig = started(machine());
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
        .map(|light| rig.send(light, Value::AxisCommand(light_to(LIGHT_HEIGHT_UM))))
        .collect();
    rig.steps(2);
    for id in moves {
        assert_eq!(rig.outcome(id), Some(Outcome::Applied));
    }

    let master = position(&rig, &distance(1));
    rig.sim.with_device::<SimEl6224, _>(master, |master| {
        let sensor = master.sensor::<SimIlr1040>(1);
        sensor.distance = -4321;
        sensor.status = QUALITY << 2;
    });
    assert_eq!(rig.command("FlipperUp", Value::Digital(true)), Some(Outcome::Applied));
    let refused = rig.command("FlipperDown", Value::Digital(true));
    assert!(
        matches!(refused, Some(Outcome::Rejected(Reason::Refused { .. }))),
        "{refused:?}"
    );

    rig.step_until("every move ends", 2000, |rig| {
        axis(rig, SLED).state == AxisState::Idle
            && LIGHTS.iter().all(|light| axis(rig, light).state == AxisState::Idle)
    });
    assert_eq!(axis(&rig, SLED).position, 300);
    for (number, light) in LIGHTS.iter().enumerate() {
        assert_eq!(axis(&rig, light).position, LIGHT_HEIGHT_UM);
        // The drive counts downwards from its reference.
        let drive = position(&rig, light);
        let at = rig.sim.with_device::<SimEcomodul, _>(drive, |drive| drive.position(number + 1));
        assert!(at < 0, "the drive stands at {at}");
    }
    assert_eq!(rig.reading(&distance(1)).value, Value::Decimal(Some(-4321.0)));
    assert_eq!(
        rig.reading(&distance_quality(1)).value,
        Value::Number(QUALITY.into())
    );
}

#[test]
fn a_light_keeps_its_reference_while_its_power_stage_is_off() {
    let mut rig = started(machine());
    let light = LIGHTS[0];
    let powered = |rig: &Rig| axis(rig, light).state != AxisState::Disabled;
    assert_eq!(command(&mut rig, light, AxisCommand::Enable), Some(Outcome::Applied));
    rig.step_until("the light is powered", 50, powered);
    assert_eq!(command(&mut rig, light, AxisCommand::Home), Some(Outcome::Applied));
    rig.step_until("the light is homed", 400, |rig| axis(rig, light).state == AxisState::Idle);

    assert_eq!(command(&mut rig, light, AxisCommand::Disable), Some(Outcome::Applied));
    rig.steps(2);
    assert_eq!(axis(&rig, light).state, AxisState::Disabled);
    assert_eq!(command(&mut rig, light, AxisCommand::Enable), Some(Outcome::Applied));
    rig.step_until("the light is powered again", 50, powered);
    assert_eq!(axis(&rig, light).state, AxisState::Idle);
}

#[test]
fn a_moving_light_refuses_a_disable_and_a_standing_one_takes_it() {
    let mut rig = started(machine());
    let light = LIGHTS[0];
    let signal = Machine::parse(&machine_file()).unwrap();
    let stated = signal.signals.iter().find(|signal| signal.name == light).unwrap().setup.clone();
    assert_eq!(stated.unwrap().disable_while_moving, LIGHTS_DISABLE_WHILE_MOVING);

    assert_eq!(command(&mut rig, light, AxisCommand::Enable), Some(Outcome::Applied));
    rig.step_until("the light is powered", 50, |rig| axis(rig, light).state != AxisState::Disabled);
    assert_eq!(command(&mut rig, light, AxisCommand::Home), Some(Outcome::Applied));
    rig.step_until("the light is homed", 400, |rig| axis(rig, light).state == AxisState::Idle);
    assert_eq!(command(&mut rig, light, light_to(LIGHT_HEIGHT_UM)), Some(Outcome::Applied));
    rig.step_until("the light moves", 50, |rig| axis(rig, light).state == AxisState::Moving);

    let refused = Some(Outcome::Rejected(Reason::Axis(AxisRefusal::Busy)));
    assert_eq!(command(&mut rig, light, AxisCommand::Disable), refused);
    rig.step_until("the light stands", 2000, |rig| axis(rig, light).state == AxisState::Idle);
    assert_eq!(axis(&rig, light).position, LIGHT_HEIGHT_UM);
    assert_eq!(command(&mut rig, light, AxisCommand::Disable), Some(Outcome::Applied));
}

#[test]
fn a_falling_safety_run_bit_stops_the_sled_and_latches_the_blocks_in_the_same_period() {
    let mut rig = started(guarded());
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

    rig.step_until("the sled stands", 300, |rig| {
        rig.sim.with_device::<SimIx7nh, _>(sled, |drive| drive.velocity_uu()) == 0
    });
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
    let mut rig = started(config(&rewired));
    rig.sim
        .with_device::<SimTerminal, _>(2, |terminal| terminal.set_input(3, true));
    rig.step();
    assert_eq!(rig.reading("Start").value, Value::Digital(true));
}

#[test]
fn a_device_table_its_model_refuses_stops_the_start_before_the_bus_is_touched() {
    let broken = machine_file().replace("sensor = \"ILR1040\"", "sensor = \"ILR9999\"");
    assert_ne!(broken, machine_file());
    let error = Rig::start(config(&broken), ring(&machine_file())).err();
    assert!(matches!(error, Some(StartError::Config(_))), "{error:?}");
}

// -- function blocks --

#[test]
fn the_green_lamp_follows_the_pallet_input_one_period_later() {
    let mut config = machine();
    green_follows_pallet(&mut config);
    let mut rig = started(config);
    let (pallets, lamps) = (position(&rig, "PalletAtA"), position(&rig, "Green"));
    let green = |rig: &Rig| {
        let description = &rig.port.description;
        let lamp = &description.targets[usize::from(description.target("Green").unwrap())];
        let others: Vec<_> = description
            .targets
            .iter()
            .filter(|target| target.device == lamp.device && target.name != lamp.name)
            .collect();
        // The lamp's bit is the one no other output of its terminal moves.
        assert!(others.iter().all(|other| rig.reading(&other.name).value == Value::Digital(false)));
        rig.sim.outputs(lamps) != [0]
    };
    rig.sim
        .with_device::<SimTerminal, _>(pallets, |terminal| terminal.set_input(0, true));
    rig.step();
    assert_eq!(rig.reading("Green").value, Value::Digital(true));
    assert!(!green(&rig), "set in this period, exchanged in the next");
    rig.step();
    assert!(green(&rig));

    rig.sim
        .with_device::<SimTerminal, _>(pallets, |terminal| terminal.set_input(0, false));
    rig.steps(2);
    assert!(!green(&rig));
}

#[test]
fn while_the_flipper_hold_is_true_a_command_to_the_flipper_is_refused_naming_the_function() {
    let mut config = machine();
    flipper_hold(&mut config);
    let mut rig = started(config);
    assert_eq!(rig.command(FLIPPER_HOLD, Value::Digital(true)), Some(Outcome::Applied));
    let function = rig.function(FLIPPER_HOLD);
    assert!(matches!(
        rig.command("FlipperUp", Value::Digital(true)),
        Some(Outcome::Rejected(Reason::Refused { function: by, .. })) if by == function
    ));
    assert_eq!(rig.reading("FlipperUp").value, Value::Digital(false));

    assert_eq!(rig.command(FLIPPER_HOLD, Value::Digital(false)), Some(Outcome::Applied));
    assert_eq!(rig.command("FlipperUp", Value::Digital(true)), Some(Outcome::Applied));
}

/// The machine with the ejector, after it read that nothing is in front of its sensor.
fn with_ejector() -> Rig {
    let mut config = machine();
    ejector(&mut config);
    let mut rig = started(config);
    set_distance(&rig, 4 * NEAR);
    rig.steps(2);
    rig
}

fn set_distance(rig: &Rig, value: i32) {
    let master = position(rig, &distance(0));
    rig.sim.with_device::<SimEl6224, _>(master, |master| {
        master.sensor::<SimIlr1040>(0).distance = value
    });
}

/// Lets an item pass the sensor, then runs `periods` more. Returns the periods, counted from
/// the one that read the item gone, in which the valve was open.
fn pass_an_item(rig: &mut Rig, periods: usize) -> Vec<usize> {
    rig.steps(2);
    set_distance(rig, NEAR / 2);
    rig.steps(2);
    set_distance(rig, 4 * NEAR);
    let mut open = Vec::new();
    for period in 0..periods {
        rig.step();
        if rig.reading(VALVE).value == Value::Digital(true) {
            open.push(period);
        }
    }
    open
}

#[test]
fn the_ejector_opens_the_valve_delay_periods_after_the_item_passed_for_blast_periods() {
    let mut rig = with_ejector();
    assert_eq!(rig.command(EJECT, Value::Digital(true)), Some(Outcome::Applied));
    let open = pass_an_item(&mut rig, 4 * (DELAY + BLAST) as usize);
    let expected: Vec<usize> = (DELAY as usize..(DELAY + BLAST) as usize).collect();
    assert_eq!(open, expected);
    assert_eq!(rig.reading(EJECT).value, Value::Digital(false));
}

#[test]
fn an_item_passing_without_an_eject_request_is_not_ejected() {
    let mut rig = with_ejector();
    assert_eq!(pass_an_item(&mut rig, 4 * (DELAY + BLAST) as usize), Vec::<usize>::new());
}

#[test]
fn an_eject_request_while_one_is_pending_is_refused_naming_the_ejector() {
    let mut rig = with_ejector();
    assert_eq!(rig.command(EJECT, Value::Digital(true)), Some(Outcome::Applied));
    let function = rig.function(EJECTOR);
    assert!(matches!(
        rig.command(EJECT, Value::Digital(true)),
        Some(Outcome::Rejected(Reason::Refused { function: by, .. })) if by == function
    ));

    pass_an_item(&mut rig, 4 * (DELAY + BLAST) as usize);
    assert_eq!(rig.command(EJECT, Value::Digital(true)), Some(Outcome::Applied));
}

#[test]
fn a_distance_that_is_not_known_does_not_count_as_the_item_having_passed() {
    let mut rig = with_ejector();
    let master = position(&rig, &distance(0));
    rig.command(EJECT, Value::Digital(true));
    set_distance(&rig, NEAR / 2);
    rig.steps(2);
    // The sensor drops out with the item in front of it, and comes back with the item still
    // there.
    rig.sim.with_device::<SimEl6224, _>(master, |master| master.unplug(0));
    for _ in 0..4 * (DELAY + BLAST) {
        rig.step();
        assert_eq!(rig.reading(&distance(0)).value, Value::Decimal(None));
        assert_eq!(rig.reading(VALVE).value, Value::Digital(false));
    }
    rig.sim.set_failing(true);
    for _ in 0..4 * (DELAY + BLAST) {
        rig.step();
        assert_eq!(rig.reading(VALVE).value, Value::Digital(false));
    }
    assert_eq!(rig.reading(EJECT).value, Value::Digital(true), "still pending");
}

// -- a loss of control --

#[test]
fn an_outage_in_a_move_of_the_sled_brakes_it_and_switches_it_off_and_the_machine_goes_on_once_enabled_and_homed() {
    let mut rig = started(machine());
    home_sled(&mut rig);
    assert_eq!(rig.command(GREEN, Value::Digital(true)), Some(Outcome::Applied));
    let end = 1000;
    assert_eq!(command(&mut rig, SLED, sled_to(end)), Some(Outcome::Applied));
    rig.step_until("the sled is at its speed", 200, |rig| axis(rig, SLED).speed >= 190);

    let period = rig.port.description.period;
    rig.sim.set_failing(true);
    rig.steps(3 * (OUTPUTS_LET_GO_AFTER.as_micros() / period.as_micros()) as usize);
    let axis_file: toml::Table = read("axis.toml").parse().unwrap();
    let per_mm = axis_file["uu_per_mm"].as_integer().unwrap() as f64;
    let drive = position(&rig, SLED);
    let stands_at = |rig: &Rig| rig.sim.with_device::<SimIx7nh, _>(drive, |drive| drive.position_uu());
    // The simulated drive went on meanwhile.
    let at_its_return = stands_at(&rig);
    rig.sim.set_failing(false);
    rig.step_until("the sled is switched off", 100, |rig| axis(rig, SLED).state == AxisState::Disabled);
    let switched_off_at = stands_at(&rig);
    // At 200 mm/s and 1000 mm/s² it needs 20 mm.
    let braked_over_mm = f64::from(switched_off_at - at_its_return) / per_mm;
    assert!((15.0..25.0).contains(&braked_over_mm), "{braked_over_mm} mm");
    rig.steps(500);
    assert_eq!(stands_at(&rig), switched_off_at);
    assert_eq!(rig.reading(GREEN).value, Value::Digital(false));
    // The client that is there kept its heartbeat through the outage.
    assert!(!rig.changes(&alive()).contains(&Value::Digital(false)));

    home_sled(&mut rig);
    assert_eq!(command(&mut rig, SLED, sled_to(end)), Some(Outcome::Applied));
    rig.step_until("the move ends", 1000, |rig| axis(rig, SLED).state == AxisState::Idle);
    assert_eq!(axis(&rig, SLED).position, end);
}

// -- a device that lost its supply --

fn in_control(rig: &Rig) -> bool {
    rig.reading(IN_CONTROL).value == Value::Digital(true)
}

/// These devices are without their supply for longer than an output terminal keeps its outputs,
/// and the ring is set up again once they are back.
fn lose_their_supply(rig: &mut Rig, positions: &[u16]) {
    let set_ups = rig.sim.set_ups();
    let period = rig.port.description.period;
    positions.iter().for_each(|position| rig.sim.lose_supply(*position));
    rig.steps(2 * (OUTPUTS_LET_GO_AFTER.as_micros() / period.as_micros()) as usize);
    assert!(!in_control(rig));
    positions.iter().for_each(|position| rig.sim.return_supply(*position));
    rig.step_until("the machine is in control again", 1000, in_control);
    assert_eq!(rig.sim.set_ups(), set_ups + 1);
}

fn enable_and_home(rig: &mut Rig, name: &str) {
    assert_eq!(command(rig, name, AxisCommand::Enable), Some(Outcome::Applied), "{name}");
    rig.step_until("the axis is powered", 50, |rig| axis(rig, name).state != AxisState::Disabled);
    assert_eq!(command(rig, name, AxisCommand::Home), Some(Outcome::Applied), "{name}");
    rig.step_until("the axis is homed", 1000, |rig| axis(rig, name).state == AxisState::Idle);
}

/// Everything is off and stays off, and the whole machine is used again as after a start.
fn starts_anew(rig: &mut Rig) {
    let axes = || [SLED].into_iter().chain(LIGHTS);
    for _ in 0..500 {
        assert_eq!(rig.reading(GREEN).value, Value::Digital(false));
        for name in axes() {
            let AxisReading { state, speed, referenced, .. } = axis(rig, name);
            assert_eq!((state, speed, referenced), (AxisState::Disabled, 0, false), "{name}");
        }
        rig.step();
    }
    assert_eq!(rig.command(GREEN, Value::Digital(true)), Some(Outcome::Applied));
    home_sled(rig);
    LIGHTS.iter().for_each(|light| enable_and_home(rig, light));
    for name in axes() {
        let (end, there) = short_way(name);
        assert_eq!(command(rig, name, there), Some(Outcome::Applied), "{name}");
        rig.step_until("the move ends", 2000, |rig| axis(rig, name).state == AxisState::Idle);
        assert_eq!(axis(rig, name).position, end, "{name}");
    }
}

/// The machine at work: the green lamp on, the lights homed, the sled at its speed.
fn at_work() -> Rig {
    let mut rig = started(machine());
    home_sled(&mut rig);
    LIGHTS.iter().for_each(|light| enable_and_home(&mut rig, light));
    assert_eq!(rig.command(GREEN, Value::Digital(true)), Some(Outcome::Applied));
    assert_eq!(command(&mut rig, SLED, sled_to(1000)), Some(Outcome::Applied));
    rig.step_until("the sled is at its speed", 200, |rig| axis(rig, SLED).speed >= 190);
    rig
}

#[test]
fn the_machine_goes_on_after_a_terminal_lost_its_supply() {
    let mut rig = at_work();
    let terminal = position(&rig, GREEN);
    lose_their_supply(&mut rig, &[terminal]);
    starts_anew(&mut rig);
}

#[test]
fn the_machine_goes_on_after_the_sleds_drive_lost_its_supply_in_a_move() {
    let mut rig = at_work();
    let drive = position(&rig, SLED);
    lose_their_supply(&mut rig, &[drive]);
    starts_anew(&mut rig);
}

#[test]
fn the_machine_goes_on_after_the_lights_module_lost_its_supply_in_a_move() {
    let mut rig = at_work();
    let light = LIGHTS[0];
    assert_eq!(command(&mut rig, light, light_to(LIGHT_HEIGHT_UM)), Some(Outcome::Applied));
    rig.steps(5);
    assert_eq!(axis(&rig, light).state, AxisState::Moving);
    let module = position(&rig, light);
    lose_their_supply(&mut rig, &[module]);
    starts_anew(&mut rig);
}

#[test]
fn the_ring_is_not_set_up_again_before_the_sled_has_braked() {
    let mut rig = started(machine());
    home_sled(&mut rig);
    let (speed, acceleration) = (1000.0, 1200.0);
    rig.command(&format!("{SLED}.{MOVE_SPEED}"), Value::Decimal(Some(speed)));
    rig.command(&format!("{SLED}.{MOVE_ACCELERATION}"), Value::Decimal(Some(acceleration)));
    assert_eq!(command(&mut rig, SLED, sled_to(1000)), Some(Outcome::Applied));
    rig.step_until("the sled is at its speed", 200, |rig| f64::from(axis(rig, SLED).speed) >= 0.95 * speed);

    let (drive, terminal) = (position(&rig, SLED), position(&rig, GREEN));
    let set_ups = rig.sim.set_ups();
    // A dip of the supply: the terminal is there again when the server first looks.
    rig.sim.lose_supply(terminal);
    rig.sim.return_supply(terminal);
    let mut before_the_set_up = i32::MAX;
    rig.step_until("the ring is set up again", 1000, |rig| {
        let set_up = rig.sim.set_ups() > set_ups;
        if !set_up {
            before_the_set_up = rig.sim.with_device::<SimIx7nh, _>(drive, |drive| drive.velocity_uu());
        }
        set_up
    });
    assert_eq!(before_the_set_up, 0);
}

/// The value of everything the devices report, in the description's order.
fn read_of_the_devices(rig: &Rig) -> Vec<(&str, Value)> {
    let readings = &rig.state.as_ref().unwrap().readings;
    let all = rig.port.description.targets.iter().zip(readings);
    all.filter(|(target, _)| target.device.is_some())
        .map(|(target, reading)| (target.name.as_str(), reading.value))
        .collect()
}

/// The machine's devices without function blocks, which do keep what they know through a
/// set-up.
fn drivers_alone() -> Config {
    Machine::parse(&machine_file()).unwrap().config(&families())
}

/// `used`, whose devices all lose their supply now, goes on as a machine that was just started.
/// PolyMX's ring has a device of every driver.
fn goes_on_as_after_a_start(mut used: Rig) {
    let everything: Vec<u16> = (0..ring(&machine_file()).len() as u16).collect();
    lose_their_supply(&mut used, &everything);
    let mut fresh = Rig::new(drivers_alone(), ring(&machine_file()));
    let safety = position(&fresh, "SafetyActive");
    fresh.sim.with_device::<SimEk1960, _>(safety, |safety| safety.set_input(0, true));
    set_flipper_up(&fresh, true);
    fresh.step_until("the machine is in control", 5, in_control);

    let mut both = [used, fresh];
    both.iter().for_each(|rig| rig.sim.record());
    for period in 0..1000 {
        for (used, fresh) in read_of_the_devices(&both[0]).into_iter().zip(read_of_the_devices(&both[1])) {
            assert_eq!(used, fresh, "period {period}");
        }
        for rig in &mut both {
            for name in [SLED].into_iter().chain(LIGHTS) {
                match period {
                    50 => rig.send(name, Value::AxisCommand(AxisCommand::Enable)),
                    100 => rig.send(name, Value::AxisCommand(AxisCommand::Home)),
                    500 => rig.send(name, Value::AxisCommand(short_way(name).1)),
                    _ => continue,
                };
            }
            rig.step();
        }
    }
    let [used, fresh] = both.each_ref().map(|rig| rig.sim.recorded());
    assert!(used == fresh, "the devices got other outputs");
    assert_eq!(axis(&both[0], SLED).position, short_way(SLED).0);
}

/// Every output on that is allowed on, every axis homed and on its way.
fn drivers_at_work() -> Rig {
    let mut rig = started(drivers_alone());
    let targets = &rig.port.description.targets;
    let outputs = targets.iter().filter(|target| target.kind == TargetKind::Digital && target.writable);
    let outputs: Vec<String> = outputs.map(|target| target.name.clone()).collect();
    for output in outputs {
        rig.command(&output, Value::Digital(true));
    }
    assert_eq!(rig.reading(GREEN).value, Value::Digital(true));
    for name in [SLED].into_iter().chain(LIGHTS) {
        enable_and_home(&mut rig, name);
    }
    for name in [SLED].into_iter().chain(LIGHTS) {
        assert_eq!(command(&mut rig, name, short_way(name).1), Some(Outcome::Applied));
    }
    rig
}

#[test]
fn every_driver_begins_anew_after_a_set_up_in_the_middle_of_its_work() {
    goes_on_as_after_a_start(drivers_at_work());
}

#[test]
fn every_driver_begins_anew_after_a_set_up_of_drives_that_had_a_fault() {
    let mut used = drivers_at_work();
    used.sim.with_device::<SimIx7nh, _>(position(&used, SLED), |drive| drive.inject_fault(0x210));
    let module = position(&used, LIGHTS[0]);
    used.sim.with_device::<SimEcomodul, _>(module, |module| module.inject_fault(1, 0x7500));
    used.steps(5);
    for name in [SLED, LIGHTS[0]] {
        assert_eq!(axis(&used, name).state, AxisState::Error, "{name}");
    }
    goes_on_as_after_a_start(used);
}

// -- invariant, not a behaviour: a period of the whole ring doesn't allocate --

#[test]
fn periods_of_the_whole_ring_at_work_dont_allocate() {
    let mut config = guarded();
    green_follows_pallet(&mut config);
    flipper_hold(&mut config);
    ejector(&mut config);
    let mut rig = started(config);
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
                    rig.send(light, Value::AxisCommand(light_to(LIGHT_HEIGHT_UM / 2)));
                }
            }
            500 => rig
                .sim
                .with_device::<SimEk1960, _>(safety, |safety| safety.set_input(0, false)),
            600 => rig
                .sim
                .with_device::<SimEk1960, _>(safety, |safety| safety.set_input(0, true)),
            // The server is late: control of the machine is lost.
            320 | 700 => rig.stall(OUTPUTS_LET_GO_AFTER),
            _ => {}
        }
        rig.send("Green", Value::Digital(period % 2 == 0));
        rig.send("FlipperUp", Value::Digital(period % 3 == 0));
        rig.send(FLIPPER_HOLD, Value::Digital(period % 50 < 25));
        rig.send(EJECT, Value::Digital(true));
        set_distance(&rig, if period % 40 < 20 { NEAR / 2 } else { 4 * NEAR });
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
    let blasts = rig.changes(VALVE).len() / 2;
    assert!(blasts > 10, "the ejector ran: {blasts} blasts");
}

// -- the function blocks of the file --

/// The file's blocks of one type, each with its name.
fn blocks_of_type(block_type: &str) -> Vec<(String, toml::Table)> {
    let file: toml::Table = machine_file().parse().unwrap();
    let blocks = file["function"].as_table().unwrap().iter();
    let of_type = blocks.filter(|(_, block)| block["type"].as_str() == Some(block_type));
    of_type.map(|(name, block)| (name.clone(), block.as_table().unwrap().clone())).collect()
}

#[test]
fn every_interlock_of_0_0_5_is_a_function_block_of_the_file_with_the_same_members() {
    let source: toml::Table = read("machine.toml").parse().unwrap();
    let declared: Vec<toml::Value> =
        source["interlock"].as_array().unwrap().iter().map(|interlock| interlock["members"].clone()).collect();
    let written: Vec<toml::Value> =
        blocks_of_type("mutually_exclusive").into_iter().map(|(_, block)| block["members"].clone()).collect();
    assert!(!declared.is_empty());
    assert_eq!(written[..declared.len()], declared);
}

#[test]
fn the_sleds_vacuum_valves_are_interlocked_though_they_sit_on_two_terminals() {
    let file: toml::Table = machine_file().parse().unwrap();
    let block = file["function"][SLED_VACUUM_INTERLOCK].as_table().unwrap();
    let members: Vec<&str> = block["members"].as_array().unwrap().iter().map(|m| m.as_str().unwrap()).collect();
    let terminal = |member: &str| file["signal"][member]["device"].as_integer().unwrap();
    assert_ne!(terminal(members[0]), terminal(members[1]));

    let mut rig = started(machine());
    assert_eq!(rig.command(members[0], Value::Digital(true)), Some(Outcome::Applied));
    let function = rig.function(SLED_VACUUM_INTERLOCK);
    assert!(matches!(
        rig.command(members[1], Value::Digital(true)),
        Some(Outcome::Rejected(Reason::Refused { function: by, .. })) if by == function
    ));
}

#[test]
fn a_second_member_of_an_interlock_is_refused_naming_the_files_block() {
    let (name, block) = blocks_of_type("mutually_exclusive").remove(0);
    let members: Vec<&str> = block["members"].as_array().unwrap().iter().map(|m| m.as_str().unwrap()).collect();
    let mut rig = started(machine());
    assert_eq!(rig.command(members[0], Value::Digital(true)), Some(Outcome::Applied));
    let function = rig.function(&name);
    assert!(matches!(
        rig.command(members[1], Value::Digital(true)),
        Some(Outcome::Rejected(Reason::Refused { function: by, .. })) if by == function
    ));
}

#[test]
fn the_sleds_move_profile_is_a_function_block_of_the_file_under_the_name_the_code_gives() {
    let profiles = blocks_of_type("move_profile");
    let names: Vec<&str> = profiles.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, [SLED_PROFILE]);
    assert_eq!(profiles[0].1["axis"].as_str(), Some(SLED));
}

// -- the sled and the flipper --

/// The file's block that protects the sled and the flipper against each other.
fn protection() -> toml::Table {
    let file: toml::Table = machine_file().parse().unwrap();
    file["function"][SLED_FLIPPER_PROTECTION].as_table().unwrap().clone()
}

fn refused_by_the_protection(rig: &Rig, outcome: Option<Outcome>) -> bool {
    let block = rig.function(SLED_FLIPPER_PROTECTION);
    matches!(outcome, Some(Outcome::Rejected(Reason::Refused { function, .. })) if function == block)
}

#[test]
fn the_flipper_is_not_lowered_while_the_sled_stands_partly_under_it() {
    let block = protection();
    let from = i32::try_from(block["partly_under"]["from"].as_integer().unwrap()).unwrap();
    let mut rig = started(machine());
    home_sled(&mut rig);
    assert_eq!(command(&mut rig, SLED, sled_to(from)), Some(Outcome::Applied));
    rig.step_until("the sled stands partly under the flipper", 2000, |rig| {
        axis(rig, SLED).state == AxisState::Idle && axis(rig, SLED).position == from
    });
    let lowered = rig.command(block["lowers"].as_str().unwrap(), Value::Digital(true));
    assert!(refused_by_the_protection(&rig, lowered), "{lowered:?}");
}

#[test]
fn the_sled_does_not_move_while_the_flipper_is_not_confirmed_up() {
    let mut rig = started(machine());
    set_flipper_up(&rig, false);
    assert_eq!(command(&mut rig, SLED, AxisCommand::Enable), Some(Outcome::Applied));
    rig.step_until("the sled is powered", 50, |rig| axis(rig, SLED).state != AxisState::Disabled);
    let homed = command(&mut rig, SLED, AxisCommand::Home);
    assert!(refused_by_the_protection(&rig, homed), "{homed:?}");
}

#[test]
fn with_the_protections_bypass_on_the_sled_moves_without_the_flipper_confirmed_up() {
    let mut rig = started(machine());
    set_flipper_up(&rig, false);
    let bypass = format!("{SLED_FLIPPER_PROTECTION}.bypass");
    assert_eq!(rig.command(&bypass, Value::Digital(true)), Some(Outcome::Applied));
    home_sled(&mut rig);
    assert_eq!(rig.reading(&format!("{SLED}.{PROTECTION_BYPASSED}")).value, Value::Digital(true));
}

// -- clients that go quiet --

/// The machine file's function block for clients that go quiet.
fn fallback_block() -> toml::Table {
    let file: toml::Table = machine_file().parse().unwrap();
    file["function"][SUPERVISION].as_table().unwrap().clone()
}

/// The periods the heartbeat may keep one level.
fn quiet_periods() -> usize {
    let quiet_us = fallback_block()["quiet_ms"].as_integer().unwrap() as u64 * 1000;
    quiet_us.div_ceil(PERIOD_US) as usize
}

#[test]
fn the_sleds_stopper_torque_is_the_percent_that_0_0_5_states_in_tenths() {
    let axis: toml::Table = read("axis.toml").parse().unwrap();
    let file: toml::Table = machine_file().parse().unwrap();
    let percent = file["signal"][SLED]["stopper"]["torque_percent"].as_float().unwrap();
    assert_eq!(percent * 10.0, axis["homing"]["stopper_torque"].as_integer().unwrap() as f64);
}

/// The outputs 0.0.5 supervises, each with the fallback 0.0.5's file writes. Where the
/// file writes none, 0.0.5 switches a level off and takes an analog output to zero
/// (`server/lib/src/machine.rs`, `de_energised` and `dark`).
fn supervised_in_0_0_5() -> Vec<(String, toml::Value)> {
    let source: toml::Table = read("machine.toml").parse().unwrap();
    let mut supervised = Vec::new();
    for (section, unwritten) in [("output", toml::Value::Boolean(false)), ("analog", toml::Value::Integer(0))] {
        for (name, output) in source[section].as_table().unwrap() {
            if output.get("supervised").and_then(toml::Value::as_bool) == Some(true) {
                let fallback = output.get("fallback").cloned().unwrap_or(unwritten.clone());
                // An analog output's is in per-mille there and in percent here.
                let fallback = match fallback.as_integer() {
                    Some(per_mille) => toml::Value::Float(per_mille as f64 / 10.0),
                    None => fallback,
                };
                supervised.push((name.clone(), fallback));
            }
        }
    }
    supervised
}

/// An output 0.0.5 supervises and switches off when its client goes quiet.
fn switched_off_when_quiet() -> String {
    let off = toml::Value::Boolean(false);
    let found = supervised_in_0_0_5().into_iter().find(|(_, fallback)| *fallback == off);
    found.expect("0.0.5 supervises an output with the fallback off").0
}

#[test]
fn the_fallback_block_lists_every_output_0_0_5_supervises_with_its_fallback_and_no_other() {
    let block = fallback_block();
    let listed: Vec<(String, toml::Value)> =
        block["outputs"].as_table().unwrap().iter().map(|(name, to)| (name.clone(), to.clone())).collect();
    assert!(!listed.is_empty());
    assert_eq!(listed, supervised_in_0_0_5());
}

#[test]
fn the_fallback_block_stops_every_axis_as_0_0_5_stops_its_axes() {
    let source: toml::Table = read("machine.toml").parse().unwrap();
    assert_eq!(source["axis"]["on_supervision_loss"].as_str(), Some("stop"));
    let block = fallback_block();
    let stopped: Vec<&String> = block["axes"].as_table().unwrap().keys().collect();
    assert_eq!(stopped, [SLED].into_iter().chain(LIGHTS).collect::<Vec<_>>());
}

/// The machine without a client, with an output 0.0.5 switches off when quiet switched on
/// while the first heartbeat is not yet overdue.
fn abandoned() -> (Rig, String) {
    let output = switched_off_when_quiet();
    let mut rig = started(without_a_client(&machine_file()));
    assert_eq!(rig.command(&output, Value::Digital(true)), Some(Outcome::Applied));
    assert_eq!(rig.reading(&output).value, Value::Digital(true));
    rig.steps(quiet_periods());
    (rig, output)
}

#[test]
fn while_a_client_toggles_the_heartbeat_a_supervised_output_keeps_its_commanded_level() {
    let output = switched_off_when_quiet();
    let mut rig = started(machine());
    assert_eq!(rig.command(&output, Value::Digital(true)), Some(Outcome::Applied));
    rig.steps(3 * quiet_periods());
    assert_eq!(rig.reading(&alive()).value, Value::Digital(true));
    assert_eq!(rig.reading(&output).value, Value::Digital(true));
}

#[test]
fn without_a_heartbeat_a_supervised_output_goes_to_its_fallback() {
    let (rig, output) = abandoned();
    assert_eq!(rig.reading(&alive()).value, Value::Digital(false));
    assert_eq!(rig.reading(&output).value, Value::Digital(false));
}

#[test]
fn a_command_to_a_supervised_output_without_a_heartbeat_is_refused_naming_the_fallback_block() {
    let (mut rig, output) = abandoned();
    let function = rig.function(SUPERVISION);
    assert!(matches!(
        rig.command(&output, Value::Digital(true)),
        Some(Outcome::Rejected(Reason::Refused { function: by, .. })) if by == function
    ));
}

/// A client's sign of life: the heartbeat at the other level.
fn beat(rig: &mut Rig) {
    let level = rig.reading(&heartbeat()).value == Value::Digital(false);
    rig.send(&heartbeat(), Value::Digital(level));
}

/// Steps with a heartbeat in every period, until `done`.
fn alive_until(rig: &mut Rig, what: &str, limit: usize, done: impl Fn(&Rig) -> bool) {
    for _ in 0..limit {
        beat(rig);
        rig.step();
        if done(rig) {
            return;
        }
    }
    panic!("{what}: not within {limit} periods");
}

#[test]
fn the_sled_is_stopped_on_its_way_when_its_client_goes_quiet() {
    let mut rig = started(without_a_client(&machine_file()));
    rig.send(SLED, Value::AxisCommand(AxisCommand::Enable));
    alive_until(&mut rig, "the sled is powered", 50, |rig| axis(rig, SLED).state != AxisState::Disabled);
    rig.send(SLED, Value::AxisCommand(AxisCommand::Home));
    alive_until(&mut rig, "the sled is homed", 300, |rig| axis(rig, SLED).state == AxisState::Idle);
    // 200 mm/s: the stroke takes far longer than the heartbeat may stay away.
    rig.send(&format!("{SLED}.{MOVE_SPEED}"), Value::Decimal(Some(200.0)));
    let far_mm = 1000;
    rig.send(SLED, Value::AxisCommand(sled_to(far_mm)));
    alive_until(&mut rig, "the sled moves", 50, |rig| axis(rig, SLED).state == AxisState::Moving);

    rig.step_until("the sled stands", 10 * quiet_periods(), |rig| axis(rig, SLED).state == AxisState::Idle);
    assert_eq!(rig.reading(&alive()).value, Value::Digital(false));
    assert!(axis(&rig, SLED).position < far_mm, "{}", axis(&rig, SLED).position);
}

/// The machine running in its own thread on its simulated ring, with the light lift above the
/// port and a client of the front end.
struct WithTheLift {
    clients: Clients,
    client: Client,
    cycle: CycleThread,
    sim: SimHandle,
}

/// The whole range of an analog output, in percent.
const FULL_SCALE_PERCENT: i32 = 100;

#[test]
fn an_analog_output_is_commanded_in_percent_of_its_terminals_whole_range_of_counts_with_decimals() {
    let source: toml::Table = read("machine.toml").parse().unwrap();
    let model_at = |position: i64| {
        let devices = source["subdevice"].as_array().unwrap();
        let device = devices.iter().find(|device| device["index"].as_integer() == Some(position));
        device.expect("the analog output's terminal is declared")["model"].as_str().unwrap()
    };
    let mut rig = started(machine());
    for (name, analog) in source["analog"].as_table().unwrap() {
        let terminal = analog["device"].as_integer().unwrap();
        let channel = usize::try_from(analog["channel"].as_integer().unwrap()).unwrap();
        let (_, highest) = Terminals::count_range(model_at(terminal)).expect("an analog output terminal");
        let counts = |rig: &Rig| {
            let image = rig.sim.outputs(u16::try_from(terminal).unwrap());
            i16::from_le_bytes([image[2 * channel], image[2 * channel + 1]])
        };
        let described = &rig.port.description.targets[usize::from(rig.port.description.target(name).unwrap())];
        assert_eq!((described.kind, described.writable), (TargetKind::Decimal, true), "{name}");
        assert_eq!(described.limits_of(Quantity::Value), Some(Limits::between(0, FULL_SCALE_PERCENT)), "{name}");
        assert!(described.unit.is_some(), "{name}");

        let full = f64::from(FULL_SCALE_PERCENT);
        assert_eq!(rig.command(name, Value::Decimal(Some(full))), Some(Outcome::Applied), "{name}");
        rig.steps(2);
        assert_eq!(counts(&rig), highest, "{name}");
        // A share with decimals reaches the terminal as the nearest of its counts, and reads
        // back within half a count of what was set.
        let share = 37.5;
        assert_eq!(rig.command(name, Value::Decimal(Some(share))), Some(Outcome::Applied), "{name}");
        rig.steps(2);
        let nearest = (share / full * f64::from(highest)).round();
        assert_eq!(f64::from(counts(&rig)), nearest, "{name}");
        let Value::Decimal(Some(read_back)) = rig.reading(name).value else {
            panic!("{name} does not read as a value with decimals");
        };
        assert!((read_back - share).abs() <= full / f64::from(highest) / 2.0, "{name} reads back {read_back}");
        let beyond = rig.command(name, Value::Decimal(Some(full + 0.4)));
        assert_eq!(beyond, Some(Outcome::Rejected(Reason::OutOfRange)), "{name}");
        assert_eq!(rig.command(name, Value::Number(0)), Some(Outcome::Rejected(Reason::WrongValueKind)), "{name}");
        assert_eq!(rig.command(name, Value::Decimal(Some(0.0))), Some(Outcome::Applied), "{name}");
        rig.steps(2);
        assert_eq!(counts(&rig), 0, "{name}");
    }
}

/// How much higher the second light goes than the first, as 0.0.5's file states it.
fn second_light_higher_by() -> i32 {
    let lift: toml::Table = read("light-lift.toml").parse().unwrap();
    i32::try_from(lift["offset_um"].as_integer().unwrap()).unwrap()
}

fn with_the_lift() -> WithTheLift {
    let mut config = machine();
    let lift = light_lift(&mut config, &Machine::parse(&machine_file()).unwrap());
    let (bus, sim) = SimBus::with_ring(ring(&machine_file()), config.period());
    let (port, cycle) = ethercat_realtime::start(config, bus, RealtimeConfig::default()).unwrap();
    wait_until_in_control(&sim);
    let clients = ethercat_frontend::start(port, lift, ClientLimits::default()).unwrap();
    let client = clients.client();
    WithTheLift { clients, client, cycle, sim }
}

impl WithTheLift {
    fn target(&self, name: &str) -> TargetId {
        self.clients.description().target(name).unwrap_or_else(|| panic!("no target named {name}"))
    }

    fn described(&self, name: &str) -> &TargetInfo {
        &self.clients.description().targets[usize::from(self.target(name))]
    }

    /// The outcome of a command, also where the lift's own check refuses it at once.
    async fn outcome(&mut self, name: &str, command: AxisCommand) -> Outcome {
        let of = match self.client.command(self.target(name), Value::AxisCommand(command)).await {
            Ok(id) => id,
            Err(NotGiven::Rejected { reason, .. }) => return Outcome::Rejected(reason),
            Err(other) => panic!("{other}"),
        };
        loop {
            let message = self.client.next().await.expect("the client is connected");
            if let Message::Outcome { id, outcome, .. } = message
                && id == of
            {
                return outcome;
            }
        }
    }

    fn state(&self, axis: &str) -> AxisState {
        match self.client.read(self.target(axis)).map(|reading| reading.value) {
            Some(Value::Axis(state)) => state,
            other => panic!("{axis} reads {other:?}"),
        }
    }

    /// What a light's position part reads, or the lift's height.
    fn height(&self, of: &str) -> Option<f64> {
        match self.client.read(self.target(&format!("{of}.{POSITION}"))).map(|reading| reading.value) {
            Some(Value::Decimal(height)) => height,
            other => panic!("the height of {of} reads {other:?}"),
        }
    }

    /// The heights the lift can be sent to.
    fn travel(&self) -> Limits {
        self.described(LIGHT_LIFT).limits_of(Quantity::Position).expect("the lift states its travel")
    }

    /// Waits until `done`, looking once per period.
    fn until(&self, what: &str, done: impl Fn(&WithTheLift) -> bool) {
        let period = self.clients.description().period;
        for _ in 0..1000 {
            if done(self) {
                return;
            }
            std::thread::sleep(period);
        }
        panic!("{what}: not within 1000 periods");
    }

    /// Enables and homes both lights through the lift.
    async fn homed(mut self) -> WithTheLift {
        assert_eq!(self.outcome(LIGHT_LIFT, AxisCommand::Enable).await, Outcome::Applied);
        self.until("the lift is powered", |machine| machine.state(LIGHT_LIFT) == AxisState::NotHomed);
        assert_eq!(self.outcome(LIGHT_LIFT, AxisCommand::Home).await, Outcome::Applied);
        self.until("the lift is homed", |machine| machine.state(LIGHT_LIFT) == AxisState::Idle);
        self
    }

    /// Whether the lift stands with the first light at `height` and the second as much higher
    /// as 0.0.5's file says.
    fn stands_at(&self, height: f64) -> bool {
        let stands = self.state(LIGHT_LIFT) == AxisState::Idle;
        let of_lights = [height, height + f64::from(second_light_higher_by())];
        stands && LIGHTS.map(|light| self.height(light)) == of_lights.map(Some)
    }

    /// What a written value with decimals reads.
    fn decimal(&self, name: &str) -> f64 {
        match self.client.read(self.target(name)).map(|reading| reading.value) {
            Some(Value::Decimal(Some(decimal))) => decimal,
            other => panic!("{name} reads {other:?}"),
        }
    }

    /// What came of writing a value with decimals, also where the lift's own check refuses it
    /// at once.
    async fn written(&mut self, name: &str, value: f64) -> Outcome {
        let of = match self.client.command(self.target(name), Value::Decimal(Some(value))).await {
            Ok(id) => id,
            Err(NotGiven::Rejected { reason, .. }) => return Outcome::Rejected(reason),
            Err(other) => panic!("{other}"),
        };
        loop {
            let message = self.client.next().await.expect("the client is connected");
            if let Message::Outcome { id, outcome, .. } = message
                && id == of
            {
                return outcome;
            }
        }
    }

    fn stop(self) {
        self.cycle.stop();
        self.cycle.join();
    }
}

#[tokio::test]
async fn a_connected_client_uses_the_lift_again_after_the_lights_module_lost_its_supply() {
    let mut machine = with_the_lift().homed().await;
    let module = machine.described(LIGHTS[0]).device.unwrap();
    machine.sim.lose_supply(module);
    std::thread::sleep(2 * OUTPUTS_LET_GO_AFTER);
    machine.sim.return_supply(module);
    let refused = machine.outcome(LIGHT_LIFT, light_to(LIGHT_HEIGHT_UM)).await;
    assert_eq!(refused, Outcome::Rejected(Reason::DevicesNotReached(NotReached::DevicesMissing)));
    let in_control = machine.target(IN_CONTROL);
    machine.until("the machine is in control again", |machine| {
        machine.client.read(in_control).unwrap().value == Value::Digital(true)
    });
    assert_eq!(machine.state(LIGHT_LIFT), AxisState::Disabled);
    let mut machine = machine.homed().await;
    assert_eq!(machine.outcome(LIGHT_LIFT, light_to(LIGHT_HEIGHT_UM)).await, Outcome::Applied);
    machine.until("the lift stands there", |machine| machine.stands_at(LIGHT_HEIGHT_UM.into()));
    machine.stop();
}

#[tokio::test]
async fn the_light_lift_is_described_as_an_axis_with_the_two_lights_and_its_height_as_its_parts() {
    let machine = with_the_lift();
    let lift = machine.target(LIGHT_LIFT);
    assert_eq!(machine.described(LIGHT_LIFT).kind, TargetKind::Axis);
    for light in LIGHTS {
        assert_eq!(machine.described(light).part_of, Some(lift), "{light}");
    }
    assert_eq!(machine.described(&format!("{LIGHT_LIFT}.{POSITION}")).part_of, Some(lift));
    machine.stop();
}

#[tokio::test]
async fn the_light_lift_its_height_the_two_lights_and_their_parts_are_shown_in_one_group() {
    let machine = with_the_lift();
    let group = machine.clients.display_group(machine.target(LIGHT_LIFT)).expect("the lift states a group");
    let mut with_the_lift = vec![format!("{LIGHT_LIFT}.{POSITION}")];
    for light in LIGHTS {
        with_the_lift.extend([light.to_owned(), format!("{light}.{POSITION}")]);
    }
    for name in with_the_lift {
        assert_eq!(machine.clients.display_group(machine.target(&name)), Some(group), "{name}");
    }
    machine.stop();
}

#[tokio::test]
async fn the_machines_drawing_names_only_targets_the_machine_describes() {
    let machine = with_the_lift();
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("polymx-schematic.svg");
    let drawing = ethercat_debug_panel::Schematic::of_file(&file).unwrap();
    assert!(!drawing.targets().is_empty());
    for name in drawing.targets() {
        assert!(machine.clients.description().target(name).is_some(), "{name}");
    }
    machine.stop();
}

#[tokio::test]
async fn the_light_lifts_travel_is_the_heights_at_which_each_light_is_within_its_own() {
    let machine = with_the_lift();
    let [first, second] = LIGHTS.map(|light| machine.described(light).limits_of(Quantity::Position).unwrap());
    // The second light stands higher than the lift's height by what 0.0.5's file says.
    let higher_by = f64::from(second_light_higher_by());
    assert_ne!(higher_by, 0.0, "0.0.5's file offsets the lights");
    let of_second = Limits { min: second.min.map(|end| end - higher_by), max: second.max.map(|end| end - higher_by) };
    assert_eq!(machine.travel(), first.within(of_second));
    assert!(machine.travel().max.is_some());
    assert_eq!(machine.described(LIGHT_LIFT).unit, machine.described(LIGHTS[0]).unit);
    machine.stop();
}

#[test]
fn the_offset_between_the_lights_in_0_0_5s_file_is_the_light_lifts_own_key_of_the_machine_file() {
    let file: toml::Table = machine_file().parse().unwrap();
    let of_the_lift = file["abstraction"][LIGHT_LIFT].as_table().unwrap();
    let stated: Vec<i64> = of_the_lift.values().filter_map(toml::Value::as_integer).collect();
    assert_eq!(stated, [i64::from(second_light_higher_by())]);
    assert!(!translated().dropped.iter().any(|key| key.contains("offset")));
}

/// Whether the start refuses the machine's file with `more` written after it.
fn refused_with(more: &str) -> bool {
    let text = format!("{}\n{more}", machine_file());
    let mut config = without_a_client(&text);
    light_lift(&mut config, &Machine::parse(&text).unwrap());
    ethercat_realtime::check(config).is_err()
}

#[test]
fn a_table_of_an_abstraction_the_machine_lacks_and_a_key_the_light_lift_lacks_stop_the_start() {
    assert!(!refused_with(""));
    assert!(refused_with("[abstraction.LightLifter]\n"));
    // The file has the lift's table already; a second key in it is one the lift does not have.
    let with_a_key = machine_file().replace(&format!("[abstraction.{LIGHT_LIFT}]\n"), &format!("[abstraction.{LIGHT_LIFT}]\nheight = 1\n"));
    assert_ne!(with_a_key, machine_file());
    let mut config = without_a_client(&with_a_key);
    light_lift(&mut config, &Machine::parse(&with_a_key).unwrap());
    assert!(ethercat_realtime::check(config).is_err());
}

/// The two settings an axis's moves are made at.
const MOVE_SETTINGS: [&str; 2] = [MOVE_SPEED, MOVE_ACCELERATION];

#[tokio::test]
async fn the_lifts_move_settings_are_written_parts_of_the_lift_with_what_both_lights_take() {
    let machine = with_the_lift();
    for setting in MOVE_SETTINGS {
        let of_lift = machine.described(&format!("{LIGHT_LIFT}.{setting}"));
        let of_lights = LIGHTS.map(|light| machine.described(&format!("{light}.{setting}")));
        assert_eq!(of_lift.part_of, Some(machine.target(LIGHT_LIFT)), "{setting}");
        assert_eq!((of_lift.kind, &of_lift.unit), (of_lights[0].kind, &of_lights[0].unit), "{setting}");
        assert!(of_lift.unit.is_some(), "{setting}");
        let taken = of_lights.map(|light| light.limits_of(Quantity::Value).unwrap());
        assert_eq!(of_lift.limits_of(Quantity::Value), Some(taken[0].within(taken[1])), "{setting}");
    }
    machine.stop();
}

#[tokio::test]
async fn a_move_setting_written_to_the_lift_is_the_setting_of_both_lights() {
    let mut machine = with_the_lift();
    for setting in MOVE_SETTINGS {
        let of_lift = format!("{LIGHT_LIFT}.{setting}");
        let highest = machine.described(&of_lift).limits_of(Quantity::Value).unwrap().max.unwrap();
        let wanted = highest / 2.0;
        assert_ne!(machine.decimal(&format!("{}.{setting}", LIGHTS[0])), wanted);
        assert_eq!(machine.written(&of_lift, wanted).await, Outcome::Applied, "{setting}");
        machine.until("the lift reads the setting", |machine| machine.decimal(&of_lift) == wanted);
        for light in LIGHTS {
            assert_eq!(machine.decimal(&format!("{light}.{setting}")), wanted, "{light}.{setting}");
        }
    }
    machine.stop();
}

#[tokio::test]
async fn a_move_setting_a_light_would_not_take_is_refused_by_the_lift_and_written_to_neither() {
    let mut machine = with_the_lift();
    for setting in MOVE_SETTINGS {
        let of_lift = format!("{LIGHT_LIFT}.{setting}");
        let stood = LIGHTS.map(|light| machine.decimal(&format!("{light}.{setting}")));
        let highest = machine.described(&of_lift).limits_of(Quantity::Value).unwrap().max.unwrap();
        let above = highest + 0.5;
        assert_eq!(machine.written(&of_lift, above).await, Outcome::Rejected(Reason::OutOfRange), "{setting}");
        std::thread::sleep(5 * machine.clients.description().period);
        assert_eq!(LIGHTS.map(|light| machine.decimal(&format!("{light}.{setting}"))), stood, "{setting}");
    }
    machine.stop();
}

#[tokio::test]
async fn a_light_takes_a_command_of_its_own_while_the_lift_exists() {
    let mut machine = with_the_lift();
    assert_eq!(machine.outcome(LIGHTS[0], AxisCommand::Enable).await, Outcome::Applied);
    machine.until("the first light is powered", |machine| machine.state(LIGHTS[0]) != AxisState::Disabled);
    assert_eq!(machine.state(LIGHTS[1]), AxisState::Disabled);
    machine.stop();
}

#[tokio::test]
async fn a_move_of_the_light_lift_ends_with_the_first_light_and_the_lifts_height_at_that_height_and_the_second_higher_by_its_offset() {
    let mut machine = with_the_lift().homed().await;
    assert_eq!(machine.outcome(LIGHT_LIFT, light_to(LIGHT_HEIGHT_UM)).await, Outcome::Applied);
    let height = f64::from(LIGHT_HEIGHT_UM);
    machine.until("both lights stand at their heights", |machine| machine.stands_at(height));
    assert_eq!(machine.height(LIGHT_LIFT), Some(height));
    machine.stop();
}

#[tokio::test]
async fn a_move_by_a_distance_is_no_command_of_the_light_lift_and_no_light_moves() {
    let mut machine = with_the_lift().homed().await;
    let stood_at = LIGHTS.map(|light| machine.height(light));
    let by = AxisCommand::MoveBy { distance: LIGHT_HEIGHT_UM.into() };
    assert!(!machine.described(LIGHT_LIFT).features.contains(&by.feature().unwrap()));
    assert_eq!(machine.outcome(LIGHT_LIFT, by).await, Outcome::Rejected(Reason::NoSuchCommand));
    std::thread::sleep(5 * machine.clients.description().period);
    assert_eq!(machine.state(LIGHT_LIFT), AxisState::Idle);
    assert_eq!(LIGHTS.map(|light| machine.height(light)), stood_at);
    machine.stop();
}

#[tokio::test]
async fn a_height_outside_the_light_lifts_travel_is_refused_and_no_light_moves() {
    let mut machine = with_the_lift().homed().await;
    let stood_at = LIGHTS.map(|light| machine.height(light));
    let above = machine.travel().max.unwrap() as i32 + 1;
    assert_eq!(machine.outcome(LIGHT_LIFT, light_to(above)).await, Outcome::Rejected(Reason::OutOfRange));
    std::thread::sleep(5 * machine.clients.description().period);
    assert_eq!(machine.state(LIGHT_LIFT), AxisState::Idle);
    assert_eq!(LIGHTS.map(|light| machine.height(light)), stood_at);
    machine.stop();
}

#[tokio::test]
async fn a_fault_reset_of_the_light_lift_while_no_light_is_faulted_is_refused() {
    let mut machine = with_the_lift();
    let none_faulted = Outcome::Rejected(Reason::Axis(AxisRefusal::NotFaulted));
    assert_eq!(machine.outcome(LIGHT_LIFT, AxisCommand::ResetFault).await, none_faulted);
    machine.stop();
}

#[tokio::test]
async fn the_light_lift_takes_no_speed_or_torque_to_follow() {
    let mut machine = with_the_lift();
    let no_such = Outcome::Rejected(Reason::NoSuchCommand);
    assert_eq!(machine.outcome(LIGHT_LIFT, AxisCommand::Speed { speed: 1.0 }).await, no_such);
    assert_eq!(machine.outcome(LIGHT_LIFT, AxisCommand::Torque { torque: 1.0 }).await, no_such);
    machine.stop();
}

#[tokio::test]
async fn when_one_light_refuses_the_lifts_move_the_light_that_started_is_stopped() {
    let mut machine = with_the_lift().homed().await;
    assert_eq!(machine.outcome(LIGHTS[1], AxisCommand::Disable).await, Outcome::Applied);
    machine.until("the second light is off", |machine| machine.state(LIGHTS[1]) == AxisState::Disabled);
    let top = machine.travel().max.unwrap() as i32;
    let stood_at = machine.height(LIGHTS[0]);
    let not_enabled = Outcome::Rejected(Reason::Axis(AxisRefusal::NotEnabled));
    assert_eq!(machine.outcome(LIGHT_LIFT, light_to(top)).await, not_enabled);
    machine.until("the first light started and stands again", |machine| {
        machine.state(LIGHTS[0]) == AxisState::Idle && machine.height(LIGHTS[0]) != stood_at
    });
    let stopped_at = machine.height(LIGHTS[0]).expect("the first light's height is known");
    assert!(stopped_at < f64::from(top), "the first light went on to {stopped_at}");
    machine.stop();
}

#[tokio::test]
async fn the_light_lift_takes_no_hold_and_no_resume() {
    let mut machine = with_the_lift().homed().await;
    for command in [AxisCommand::Hold, AxisCommand::Resume] {
        assert_eq!(machine.outcome(LIGHT_LIFT, command).await, Outcome::Rejected(Reason::NoSuchCommand));
    }
    machine.stop();
}

#[tokio::test]
async fn a_cycle_that_is_stopped_while_the_lights_move_brakes_them_and_switches_them_off() {
    let mut machine = with_the_lift().homed().await;
    assert_eq!(machine.outcome(LIGHT_LIFT, light_to(LIGHT_HEIGHT_UM)).await, Outcome::Applied);
    machine.until("the lights move", |machine| {
        LIGHTS.iter().all(|light| machine.height(light) > Some(f64::from(LIGHT_HEIGHT_UM / 10)))
    });
    let drive = machine.described(LIGHTS[0]).device.expect("a light is on a drive");
    let heights = LIGHTS.map(|light| machine.target(&format!("{light}.{POSITION}")));
    let WithTheLift { clients, cycle, sim, .. } = machine;
    cycle.stop();
    cycle.join();
    let (_, last) = clients.readings(&heights);
    for (axis, height) in (1..).zip(last) {
        assert!(!sim.with_device::<SimEcomodul, _>(drive, |module| module.powered(axis)), "axis {axis}");
        let Some(Value::Decimal(Some(height))) = height.map(|reading| reading.value) else {
            panic!("axis {axis} has no height");
        };
        assert!(height < f64::from(LIGHT_HEIGHT_UM), "axis {axis} finished its move");
    }
}

#[tokio::test]
async fn a_fault_reset_of_the_light_lift_goes_to_the_faulted_light_only() {
    let mut machine = with_the_lift().homed().await;
    let drive = machine.described(LIGHTS[1]).device.expect("a light is on a drive");
    machine.sim.with_device::<SimEcomodul, _>(drive, |drive| drive.inject_fault(2, 0x7500));
    machine.until("the lift shows the fault", |machine| machine.state(LIGHT_LIFT) == AxisState::Error);
    // The first light would refuse the reset, and the lift with it.
    assert_eq!(machine.outcome(LIGHT_LIFT, AxisCommand::ResetFault).await, Outcome::Applied);
    machine.until("the fault is gone", |machine| machine.state(LIGHT_LIFT) != AxisState::Error);
    assert_eq!(machine.state(LIGHTS[0]), AxisState::Idle);
    machine.stop();
}
