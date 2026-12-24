//! The whole machine on a simulated ring: every device model behind the device interface, the
//! machine file translated from the 0.0.5 server's own files.

use ethercat_devices_beckhoff::{SimEk1960, SimEl6224, SimTerminal};
use ethercat_devices_axis::ix7nh::SimIx7nh;
use ethercat_devices_iolink::SimIlr1040;
use ethercat_port::axis_part::{MOVE_ACCELERATION, MOVE_SPEED, SAFE_TORQUE_OFF};
use ethercat_port::{
    AxisCommand, AxisState, BlockStatus, Limits, Outcome, Reason, TargetKind, Value,
};
use ethercat_machine_file::Machine;
use ethercat_realtime::{AxisReading, Config, Refusal, SequenceIo, SimDevice, StartError};
use ethercat_testkit::{CountingAllocator, Rig};
use polymx_machine::{
    LIGHTS, PERIOD_US, SLED, SLED_PROFILE, Translated, at_stop, conversions, distance,
    distance_quality, function_blocks, simulated_ring, translate,
};

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

const CONFIG: &str = "/home/cboost/Cboost/PolyMX-QC/nl-polymx-ethercat/config";

/// The simulated ring of a machine file.
fn ring(machine: &str) -> Vec<Box<dyn SimDevice>> {
    simulated_ring(&Machine::parse(machine).unwrap()).unwrap()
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

/// The 0.0.5 server's files as they are now, translated.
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

/// The configuration of a machine file, with the machine's function blocks.
fn config(machine: &str) -> Config {
    let mut config = ethercat_machine_file::config(machine, &polymx_machine::families())
        .expect("the machine file loads");
    let translated = translated();
    conversions(&mut config, &translated);
    function_blocks(&mut config, &translated);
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
    let sensor = config.measurement(&distance(0));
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

fn started(config: Config) -> Rig {
    let mut rig = Rig::new(config, ring(&machine_file()));
    let safety = position(&rig, "SafetyActive");
    rig.sim
        .with_device::<SimEk1960, _>(safety, |safety| safety.set_input(0, true));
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
    for (part, rate) in [(MOVE_SPEED, 200_000), (MOVE_ACCELERATION, 1_000_000)] {
        let written = rig.command(&format!("{SLED}.{part}"), Value::Number(rate));
        assert_eq!(written, Some(Outcome::Applied), "{part}");
    }
}

/// A move of the sled to a position in millimetres; the sled itself is in micrometres.
fn sled_to(position_mm: i32) -> AxisCommand {
    light_to(position_mm * 1000)
}

fn light_to(position: i32) -> AxisCommand {
    AxisCommand::MoveTo {
        position,
        direction: None,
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
fn the_sleds_scale_travel_and_speeds_are_kept_for_the_machine_and_not_given_to_the_drive() {
    let axis: toml::Table = read("axis.toml").parse().unwrap();
    let source = |key: &str| axis[key].as_integer().unwrap();
    let translated = translated();
    let machine = Machine::parse(&translated.machine).unwrap();
    let sled = machine.signals.iter().find(|signal| signal.name == SLED).unwrap();
    let drive = &machine.device(sled.device).unwrap().config;

    assert_eq!(i64::from(translated.sled_uu_per_mm.get()), source("uu_per_mm"));
    assert!(!drive.contains_key("uu_per_mm"));
    let um = 1000;
    assert_eq!(
        translated.sled_travel_um,
        Limits::between(source("safety_margin_mm") * um, source("max_travel_mm") * um)
    );
    let per_mm = source("uu_per_mm");
    assert_eq!(translated.sled_speed_um.max, Some(source("speed_max_uu") * um / per_mm));
    assert_eq!(translated.sled_acceleration_um.max, Some(source("accel_max_uu") * um / per_mm));
    assert!(!drive.contains_key("speed_max_uu") && !drive.contains_key("accel_max_uu"));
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
        TargetKind::DigitalIn,
        TargetKind::DigitalOut,
        TargetKind::NumberOut,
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
fn the_sleds_stroke_with_two_speed_changes_passes_the_stretch_between_them_slowly_without_a_stop() {
    let mut rig = started(machine());
    home_sled(&mut rig);
    // In millimetres and millimetres per second; the sled itself is in micrometres.
    let (fast, slow, slow_from, fast_from, end) = (1000, 480, 120, 950, 1206);
    let um = |mm: i32| Value::Number(mm * 1000);
    let changes = [("at_1", slow_from), ("speed_1", slow), ("at_2", fast_from), ("speed_2", fast)];
    for (signal, mm) in changes {
        rig.send(&format!("{SLED_PROFILE}.{signal}"), um(mm));
    }
    rig.send(&format!("{SLED_PROFILE}.count"), Value::Number(2));
    rig.send(&format!("{SLED}.{MOVE_SPEED}"), um(fast));
    rig.send(&format!("{SLED}.{MOVE_ACCELERATION}"), um(6000));
    assert_eq!(command(&mut rig, SLED, sled_to(end)), Some(Outcome::Applied));

    // By 240 mm the sled has braked to the slow speed, at 6000 mm/s².
    let slowly = 240_000..fast_from * 1000;
    let (mut fastest_between, mut fastest_after, mut slowest) = (0, 0, i32::MAX);
    rig.step_until("the stroke ends", 1000, |rig| {
        let sled = axis(rig, SLED);
        if slowly.contains(&sled.position) {
            fastest_between = fastest_between.max(sled.speed);
        } else if sled.position >= slowly.end {
            fastest_after = fastest_after.max(sled.speed);
        }
        if (100_000..1_100_000).contains(&sled.position) {
            slowest = slowest.min(sled.speed);
        }
        sled.state != AxisState::Moving
    });
    assert_eq!(axis(&rig, SLED).state, AxisState::Idle);
    assert_eq!(axis(&rig, SLED).position, end * 1000);
    assert!(fastest_between <= slow * 1000, "{fastest_between}");
    assert!(fastest_after > slow * 1000, "{fastest_after}");
    assert!(slowest >= slow * 1000 - 1000, "{slowest}");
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
        .map(|light| rig.send(light, Value::AxisCommand(light_to(-80_000))))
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
    assert_eq!(axis(&rig, SLED).position, 300_000);
    for light in LIGHTS {
        assert_eq!(axis(&rig, light).position, -80_000);
    }
    assert_eq!(rig.reading(&distance(1)).value, Value::Measurement(Some(-4321.0)));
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
    let error = Rig::start(config(&broken), ring(&broken)).err();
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
    assert_eq!(pass_an_item(&mut rig, 4 * (DELAY + BLAST) as usize), []);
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
        assert_eq!(rig.reading(&distance(0)).value, Value::Measurement(None));
        assert_eq!(rig.reading(VALVE).value, Value::Digital(false));
    }
    rig.sim.set_failing(true);
    for _ in 0..4 * (DELAY + BLAST) {
        rig.step();
        assert_eq!(rig.reading(VALVE).value, Value::Digital(false));
    }
    assert_eq!(rig.reading(EJECT).value, Value::Digital(true), "still pending");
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

const SUPERVISION: &str = "Supervision";
const HEARTBEAT: &str = "Heartbeat";
/// True while the heartbeat toggles.
const CLIENT_ALIVE: &str = "ClientAlive";
/// Periods without a heartbeat after which the supervised outputs go to their fallback.
const QUIET: u32 = 5;

/// Supervision as a machine's function block: a client toggles the heartbeat signal. Once it
/// kept one level for `QUIET` periods, every listed output is set to its fallback in every
/// period and a command to one is refused, until the heartbeat toggles again.
fn supervision(config: &mut Config, fallbacks: &[(&str, bool)]) {
    let heartbeat = config.virtual_signal(HEARTBEAT, false).client_writable();
    let alive = config.virtual_signal(CLIENT_ALIVE, true).read_only();
    let outputs: Vec<_> = fallbacks
        .iter()
        .map(|(name, level)| (config.output(name), *level))
        .collect();

    let supervised: Vec<_> = outputs.iter().map(|(output, _)| output.id()).collect();
    config.on_command(SUPERVISION, move |io, command| {
        match !io.read(alive) && supervised.contains(&command.target) {
            true => Err(Refusal("no heartbeat from a client")),
            false => Ok(()),
        }
    });

    let (mut last, mut quiet) = (false, 0_u32);
    config.on_cycle(SUPERVISION, move |io| {
        let beat = io.read(heartbeat);
        quiet = if beat == last { quiet.saturating_add(1) } else { 0 };
        last = beat;
        io.set(alive, quiet < QUIET);
        if quiet >= QUIET {
            for (output, level) in &outputs {
                io.set(*output, *level);
            }
        }
    });
}

/// The machine with the flipper's vacuum supervised and switched on by a client.
fn supervised() -> Rig {
    let mut config = machine();
    supervision(&mut config, &[("FlipperVacuum", false)]);
    let mut rig = started(config);
    assert_eq!(rig.command(HEARTBEAT, Value::Digital(true)), Some(Outcome::Applied));
    assert_eq!(rig.command("FlipperVacuum", Value::Digital(true)), Some(Outcome::Applied));
    rig
}

#[test]
fn while_the_heartbeat_toggles_a_supervised_output_keeps_its_commanded_level() {
    let mut rig = supervised();
    let mut beat = true;
    for _ in 0..4 * QUIET {
        beat = !beat;
        assert_eq!(rig.command(HEARTBEAT, Value::Digital(beat)), Some(Outcome::Applied));
        assert_eq!(rig.reading("FlipperVacuum").value, Value::Digital(true));
    }
}

#[test]
fn after_quiet_periods_without_a_heartbeat_a_supervised_output_goes_to_its_fallback() {
    let mut rig = supervised();
    rig.steps(2 * QUIET as usize);
    assert_eq!(rig.reading("FlipperVacuum").value, Value::Digital(false));
}

#[test]
fn a_command_to_a_supervised_output_without_a_heartbeat_is_refused_naming_the_supervision() {
    let mut rig = supervised();
    rig.steps(2 * QUIET as usize);
    let function = rig.function(SUPERVISION);
    assert!(matches!(
        rig.command("FlipperVacuum", Value::Digital(true)),
        Some(Outcome::Rejected(Reason::Refused { function: by, .. })) if by == function
    ));
    assert_eq!(rig.reading(CLIENT_ALIVE).value, Value::Digital(false));
}
