//! The EK1960 driver on a simulated ring, through the cycle: the safety project's mapping read
//! at startup, standard signals, function blocks, the stop latch, a function gating a terminal
//! output on a safety bit, and a bus failure.

use ethercat_devices_beckhoff::{BLOCK_DIAGNOSIS, Ek1960Factory, SimEk1960, SimTerminal, Terminals};
use ethercat_port::{Outcome, Reason, Value};
use ethercat_machine_file::Families;
use ethercat_realtime::{Config, RealtimeConfig, SimBus, SimHandle, StartError, build};
use ethercat_testkit::{CountingAllocator, Rig, SimDevice, ring};

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

const SAFETY: &str = include_str!("machines/safety.toml");
const EK1960: u16 = 1;
const LAMPS: u16 = 2;
/// The EK1960's stop condition: its model and position, then `stop`.
const STOP: &str = "EK1960-0000@1.stop";
/// The machine file's subindexes of the blocks' info entries.
const S11: u8 = 0x0F;
const LIGHT_CURTAIN: u8 = 0x14;
/// The machine file's channels.
const TRIGGER: u8 = 0;
const LOCK_FAULT: u8 = 32;
const ACK: u8 = 7;
const RESET: u8 = 0;

const RUN: u8 = 1;
const SAFE: u8 = 3;
const START: u8 = 6;

fn families() -> Families {
    Families::new().family(Terminals).family(Ek1960Factory)
}

/// The configuration a machine file gives with the test's device models.
fn config(machine: &str) -> Config {
    ethercat_machine_file::config(machine, &families()).expect("the machine file loads")
}

const LAMP_NEEDS_SAFETY: &str = "LampNeedsSafety";

/// Sets the lamp off in every period that doesn't read the safety bit high.
fn lamp_needs_safety(config: &mut Config) {
    let (safety, lamp) = (config.input("SafetyActive"), config.output("Lamp"));
    config.on_cycle(LAMP_NEEDS_SAFETY, move |io| {
        if io.read(safety) != Some(true) {
            io.set(lamp, false);
        }
    });
}

/// The test machine's ring with the controller prepared by `prepare`.
fn ring(prepare: impl FnOnce(&mut SimEk1960)) -> Vec<Box<dyn SimDevice>> {
    let mut controller = SimEk1960::new();
    prepare(&mut controller);
    ring![
        SimTerminal::new("EK1100"),
        controller,
        SimTerminal::new("EL2008")
    ]
}

fn ek1960<R>(rig: &Rig, f: impl FnOnce(&mut SimEk1960) -> R) -> R {
    rig.sim.with_device::<SimEk1960, _>(EK1960, f)
}

fn started_on(machine: &str, prepare: impl FnOnce(&mut SimEk1960)) -> Rig {
    Rig::new(config(machine), ring(prepare))
}

/// The test machine with its function block, its trigger high and its blocks running.
fn running() -> Rig {
    let mut config = config(SAFETY);
    lamp_needs_safety(&mut config);
    let ring = ring(|sim| {
        sim.set_input(TRIGGER, true);
        sim.set_block(S11, RUN, 0);
        sim.set_block(LIGHT_CURTAIN, RUN, 0);
    });
    let mut rig = Rig::new(config, ring);
    rig.step();
    rig
}

/// A start that fails, with the simulated ring it failed on.
fn refused(machine: &str, prepare: impl FnOnce(&mut SimEk1960)) -> (StartError, SimHandle) {
    let config = config(machine);
    let (bus, sim) = SimBus::with_ring(ring(prepare), config.period());
    let error = build(config, bus, &RealtimeConfig::default())
        .err()
        .expect("the start fails");
    (error, sim)
}

/// The test machine with `stop_trigger` moved from SafetyActive to `signal`.
fn stop_trigger_on(signal: &str) -> String {
    SAFETY.replace("stop_trigger = true\n", "").replace(
        &format!("[signal.{signal}]\n"),
        &format!("[signal.{signal}]\nstop_trigger = true\n"),
    )
}

/// A block's state and its diagnosis.
fn block(rig: &Rig, name: &str) -> (Value, Value) {
    (rig.reading(name).value, rig.reading(&format!("{name}.{BLOCK_DIAGNOSIS}")).value)
}

/// The same as of the last stop.
fn block_at_stop(rig: &Rig, name: &str) -> (Value, Value) {
    let latched = |signal: String| rig.reading(&format!("{signal}.at_stop")).value;
    (latched(name.to_owned()), latched(format!("{name}.{BLOCK_DIAGNOSIS}")))
}

fn status(state: u8, diag: u16) -> (Value, Value) {
    (Value::whole(state.into()), Value::whole(diag.into()))
}

fn digital(rig: &Rig, name: &str) -> bool {
    rig.reading(name).value == Value::Digital(true)
}

fn period(rig: &Rig) -> u64 {
    rig.state.as_ref().unwrap().period
}

/// A safety project that puts the standard signals and one block at offsets that are not byte
/// aligned: 5 bits of padding before the inputs, 3 before the outputs.
fn unaligned(sim: &mut SimEk1960) {
    sim.set_mapping(
        &[(
            0x1BF0,
            &[
                0x0000_0005,
                0xF688_0028,
                0xF188_0F08,
                0xF18C_0F10,
                0xF188_1408,
                0xF18C_1410,
            ],
        )],
        &[(0x17F0, &[0x0000_0003, 0xF788_0008])],
    );
}

// -- startup: the safety project's mapping against the machine file --

#[test]
fn inputs_and_outputs_at_an_unaligned_bit_offset_read_and_write_their_own_bits() {
    let mut rig = started_on(SAFETY, |sim| {
        unaligned(sim);
        sim.set_input(TRIGGER, true);
        sim.set_input(LOCK_FAULT, true);
        sim.set_block(S11, SAFE, 0x0101);
    });
    rig.step();
    assert!(digital(&rig, "SafetyActive"));
    assert!(digital(&rig, "SafetyLockFault"));
    assert!(!digital(&rig, "SafetyDoorLocked"));
    assert_eq!(block(&rig, "FB_EStop_S11"), status(SAFE, 0x0101));

    assert_eq!(rig.command("SafetyAck", Value::Digital(true)), Some(Outcome::Applied));
    // Channel 7 behind 3 bits of padding: bit 10 of the output image, nothing else.
    assert_eq!(rig.sim.outputs(EK1960), [0x00, 0x04]);
    assert!(ek1960(&rig, |sim| sim.output(ACK)));
}

#[test]
fn the_rigs_v5_door_lock_fault_on_bit_32_reaches_its_channel() {
    let mut rig = started_on(SAFETY, |sim| {
        sim.set_input(TRIGGER, true);
        sim.set_input(29, true);
        sim.set_input(LOCK_FAULT, true);
    });
    rig.step();
    assert!(digital(&rig, "SafetyActive"));
    assert!(digital(&rig, "SafetyDoorLocked"));
    assert!(digital(&rig, "SafetyLockFault"));
}

#[test]
fn an_image_with_bytes_no_entry_claims_is_taken() {
    // The rig's output PDOs end in 16 bits of padding behind the 8 standard bits.
    let mut rig = started_on(SAFETY, |_| ());
    rig.step();
    assert_eq!(rig.sim.outputs(EK1960).len(), 3);
}

#[test]
fn startup_writes_no_object_of_the_controller() {
    let rig = started_on(SAFETY, |_| ());
    assert!(
        rig.sim
            .sdo_writes()
            .iter()
            .all(|(position, ..)| *position != EK1960)
    );
}

fn bus_error(error: StartError) -> String {
    let StartError::Bus(message) = error else {
        panic!("expected a bus error, got {error:?}");
    };
    message
}

#[test]
fn a_device_mapping_another_count_of_standard_inputs_stops_the_start_naming_the_device() {
    let (error, _) = refused(SAFETY, |sim| {
        sim.set_mapping(&[(0x1BF0, &[0xF688_0020])], &[(0x17F0, &[0xF788_0008])]);
    });
    let message = bus_error(error);
    assert!(message.contains(&format!("position {EK1960}")), "{message}");
    assert!(message.contains("0xF688"), "{message}");
}

#[test]
fn a_device_mapping_another_count_of_standard_outputs_stops_the_start_naming_the_device() {
    let (error, _) = refused(SAFETY, |sim| {
        sim.set_mapping(
            &[(
                0x1BF0,
                &[0xF688_0028, 0xF188_0F08, 0xF18C_0F10, 0xF188_1408, 0xF18C_1410],
            )],
            &[(0x17F0, &[0xF788_0010])],
        );
    });
    let message = bus_error(error);
    assert!(message.contains(&format!("position {EK1960}")), "{message}");
    assert!(message.contains("0xF788"), "{message}");
}

#[test]
fn a_block_whose_entry_the_project_does_not_map_stops_the_start_naming_the_block() {
    let text = SAFETY.replace("0xF188:14", "0xF188:16");
    let (error, _) = refused(&text, |_| ());
    let message = bus_error(error);
    assert!(message.contains(&format!("position {EK1960}")), "{message}");
    assert!(message.contains("FB_LightCurtain"), "{message}");
    assert!(message.contains("0xF188:16"), "{message}");
}

// -- machine file errors, before the bus is touched --

fn refused_before_the_bus(machine: &str) {
    let (error, sim) = refused(machine, |_| ());
    assert!(matches!(error, StartError::Config(_)), "{error:?}");
    assert_eq!(
        sim.with_device::<SimEk1960, _>(EK1960, |sim| sim.sdo_reads()),
        0
    );
}

#[test]
fn a_channel_beyond_the_declared_count_is_refused_before_the_bus_is_touched() {
    refused_before_the_bus(&SAFETY.replace("channel = 32", "channel = 40"));
    refused_before_the_bus(&SAFETY.replace("channel = 7", "channel = 8"));
}

#[test]
fn a_block_address_that_does_not_parse_is_refused_before_the_bus_is_touched() {
    refused_before_the_bus(&SAFETY.replacen("\"0xF188:0F\"", "\"F188:0F\"", 1));
}

#[test]
fn a_block_entry_given_to_two_signals_is_refused_before_the_bus_is_touched() {
    refused_before_the_bus(&SAFETY.replace("\"0xF188:14\"", "\"0xF188:0F\""));
}

#[test]
fn a_blocks_latched_copy_is_named_after_the_block_and_described_as_its_part() {
    let rig = started_on(SAFETY, |_| ());
    let description = &rig.port.description;
    let block = description.target("FB_LightCurtain").unwrap();
    let latched = description.target("FB_LightCurtain.at_stop").expect("named after the block");
    assert_eq!(description.targets[usize::from(latched)].part_of, Some(block));
}

#[test]
fn a_device_without_a_stop_trigger_has_no_latched_copies() {
    let rig = started_on(&SAFETY.replace("stop_trigger = true\n", ""), |_| ());
    assert_eq!(rig.port.description.target("FB_LightCurtain.at_stop"), None);
}

#[test]
fn a_stop_trigger_that_is_not_an_input_of_the_device_is_refused_before_the_bus_is_touched() {
    refused_before_the_bus(&stop_trigger_on("SafetyReset"));
    refused_before_the_bus(&stop_trigger_on("Lamp"));
}

#[test]
fn a_second_stop_trigger_on_the_device_is_refused_before_the_bus_is_touched() {
    refused_before_the_bus(&SAFETY.replace(
        "[signal.SafetyDoorLocked]\n",
        "[signal.SafetyDoorLocked]\nstop_trigger = true\n",
    ));
}

#[test]
fn an_unknown_key_is_refused_before_the_bus_is_touched() {
    refused_before_the_bus(&SAFETY.replace("stop_trigger = true", "stop_trigger = true\nlatched = true"));
    refused_before_the_bus(&SAFETY.replace("outputs = 8", "outputs = 8\nblocks = 2"));
}

#[test]
fn a_count_wider_than_a_digital_image_is_refused_before_the_bus_is_touched() {
    refused_before_the_bus(&SAFETY.replace("outputs = 8", "outputs = 33"));
    refused_before_the_bus(&SAFETY.replace("inputs = 40", "inputs = 65"));
}

#[test]
fn a_signal_with_neither_a_channel_nor_both_block_entries_is_refused_before_the_bus_is_touched()
{
    refused_before_the_bus(&SAFETY.replacen("diag = \"0xF18C:0F\"\n", "", 1));
}

#[test]
fn two_signals_on_one_channel_of_a_direction_are_refused_before_the_bus_is_touched() {
    refused_before_the_bus(&SAFETY.replace("channel = 29", "channel = 0"));
}

// -- function blocks --

#[test]
fn block_state_and_diagnosis_are_read_from_their_entries() {
    let mut rig = running();
    ek1960(&rig, |sim| sim.set_block(LIGHT_CURTAIN, 4, 0x0001));
    rig.step();
    assert_eq!(block(&rig, "FB_EStop_S11"), status(RUN, 0));
    assert_eq!(block(&rig, "FB_LightCurtain"), status(4, 0x0001));
    assert_eq!(rig.reading("FB_LightCurtain").fresh_at, Some(period(&rig)));
}

#[test]
fn every_block_reads_no_data_before_the_first_exchange() {
    let mut rig = started_on(SAFETY, |sim| sim.set_block(S11, RUN, 0));
    rig.sim.set_failing(true);
    rig.step();
    assert_eq!(block(&rig, "FB_EStop_S11"), status(0, 0));
    assert_eq!(rig.reading("FB_EStop_S11").fresh_at, None);
}

#[test]
fn a_state_without_a_name_is_read_as_its_number() {
    let mut rig = running();
    let machine = &rig.port.description;
    let described = &machine.targets[usize::from(machine.target("FB_LightCurtain").unwrap())];
    let name = |state: u8| described.meaning_of(state.into());
    assert!(name(RUN).is_some());
    let unnamed = (0..=u8::MAX).find(|state| name(*state).is_none()).unwrap();
    ek1960(&rig, |sim| sim.set_block(LIGHT_CURTAIN, unnamed, u16::MAX));
    rig.step();
    assert_eq!(block(&rig, "FB_LightCurtain"), status(unnamed, u16::MAX));
}

#[test]
fn a_failed_exchange_leaves_inputs_and_blocks_stale() {
    let mut rig = running();
    let read_at = period(&rig);
    rig.sim.set_failing(true);
    rig.steps(3);
    for name in ["FB_EStop_S11", "SafetyActive"] {
        assert_eq!(rig.reading(name).fresh_at, Some(read_at), "{name}");
    }
    rig.sim.set_failing(false);
    rig.step();
    assert_eq!(rig.reading("FB_EStop_S11").fresh_at, Some(period(&rig)));
}

// -- the stop latch --

fn trip(rig: &mut Rig, light_curtain: (u8, u16)) {
    ek1960(rig, |sim| {
        sim.set_block(LIGHT_CURTAIN, light_curtain.0, light_curtain.1);
        sim.set_input(TRIGGER, false);
    });
    rig.step();
}

#[test]
fn a_falling_trigger_latches_the_blocks_into_the_at_stop_targets_and_raises_stop_once() {
    let mut rig = running();
    trip(&mut rig, (SAFE, 0x0001));
    let stopped_at = period(&rig);
    rig.steps(3);
    assert_eq!(block_at_stop(&rig, "FB_LightCurtain"), status(SAFE, 0x0001));
    assert_eq!(block_at_stop(&rig, "FB_EStop_S11"), status(RUN, 0));
    // Fresh as of the period the trigger fell, which dates the latch.
    assert_eq!(
        rig.reading("FB_LightCurtain.at_stop").fresh_at,
        Some(stopped_at)
    );
    assert_eq!(rig.edges(STOP), (1, 0));
}

#[test]
fn a_falling_trigger_latches_the_inputs_as_the_machine_reads_them_until_the_next_stop() {
    let door = "[signal.SafetyDoorLocked]\n";
    let text = SAFETY.replace(door, &format!("{door}active_low = true\n"));
    let mut rig = started_on(&text, |sim| sim.set_input(TRIGGER, true));
    rig.step();
    let latched = |rig: &Rig| ["SafetyActive", "SafetyDoorLocked", "SafetyLockFault"].map(|input| {
        rig.reading(&format!("{input}.at_stop")).value
    });
    assert_eq!(rig.reading("SafetyDoorLocked.at_stop").fresh_at, None);

    ek1960(&rig, |sim| sim.set_input(LOCK_FAULT, true));
    trip(&mut rig, (SAFE, 0));
    let at_the_stop = [false, true, true].map(Value::Digital);
    assert_eq!(latched(&rig), at_the_stop);
    assert_eq!(rig.reading("SafetyDoorLocked.at_stop").fresh_at, Some(period(&rig)));

    ek1960(&rig, |sim| sim.set_input(LOCK_FAULT, false));
    rig.steps(2);
    assert_eq!(latched(&rig), at_the_stop);
}

#[test]
fn later_block_changes_do_not_alter_the_latched_values() {
    let mut rig = running();
    trip(&mut rig, (SAFE, 0));
    ek1960(&rig, |sim| sim.set_block(LIGHT_CURTAIN, START, 0x0002));
    rig.steps(2);
    assert_eq!(block(&rig, "FB_LightCurtain"), status(START, 0x0002));
    assert_eq!(block_at_stop(&rig, "FB_LightCurtain"), status(SAFE, 0));
}

#[test]
fn the_stop_condition_clears_when_the_trigger_is_high_again() {
    let mut rig = running();
    trip(&mut rig, (SAFE, 0));
    ek1960(&rig, |sim| sim.set_input(TRIGGER, true));
    rig.steps(2);
    assert_eq!(rig.edges(STOP), (1, 1));
}

#[test]
fn a_newer_stop_replaces_the_latched_values() {
    let mut rig = running();
    trip(&mut rig, (SAFE, 0));
    ek1960(&rig, |sim| {
        sim.set_block(LIGHT_CURTAIN, RUN, 0);
        sim.set_input(TRIGGER, true);
    });
    rig.step();
    trip(&mut rig, (4, 0x0003));
    assert_eq!(block_at_stop(&rig, "FB_LightCurtain"), status(4, 0x0003));
    assert_eq!(
        rig.reading("FB_LightCurtain.at_stop").fresh_at,
        Some(period(&rig))
    );
    assert_eq!(rig.edges(STOP), (2, 1));
}

#[test]
fn a_trigger_low_from_the_first_exchange_raises_stop_and_latches_no_block() {
    let mut rig = started_on(SAFETY, |sim| sim.set_block(LIGHT_CURTAIN, SAFE, 0));
    rig.steps(3);
    assert_eq!(block_at_stop(&rig, "FB_LightCurtain"), status(0, 0));
    assert_eq!(rig.reading("FB_LightCurtain.at_stop").fresh_at, None);
    assert_eq!(rig.edges(STOP), (1, 0));
}

#[test]
fn an_active_low_trigger_stops_as_its_signal_falls_which_is_as_its_wire_rises() {
    let trigger = "group = \"Safety\"\nstop_trigger = true\n";
    let text = SAFETY.replace(trigger, &format!("{trigger}active_low = true\n"));
    let mut rig = started_on(&text, |sim| sim.set_block(LIGHT_CURTAIN, SAFE, 0x0001));
    rig.step();
    assert!(digital(&rig, "SafetyActive"));
    assert_eq!(rig.edges(STOP), (0, 0));
    ek1960(&rig, |sim| sim.set_input(TRIGGER, true));
    rig.step();
    assert!(!digital(&rig, "SafetyActive"));
    assert_eq!(rig.edges(STOP), (1, 0));
    assert_eq!(block_at_stop(&rig, "FB_LightCurtain"), status(SAFE, 0x0001));
    ek1960(&rig, |sim| sim.set_input(TRIGGER, false));
    rig.step();
    assert_eq!(rig.edges(STOP), (1, 1));
}

#[test]
fn a_trigger_that_rises_latches_no_block_and_clears_stop() {
    let mut rig = started_on(SAFETY, |_| ());
    rig.step();
    ek1960(&rig, |sim| sim.set_input(TRIGGER, true));
    rig.steps(2);
    assert_eq!(rig.reading("FB_LightCurtain.at_stop").fresh_at, None);
    assert_eq!(rig.edges(STOP), (1, 1));
}

#[test]
fn the_trigger_is_read_from_its_own_channel() {
    let text = stop_trigger_on("SafetyDoorLocked");
    let mut rig = started_on(&text, |sim| sim.set_input(29, true));
    rig.step();
    ek1960(&rig, |sim| sim.set_input(TRIGGER, false));
    rig.step();
    assert_eq!(rig.edges(STOP), (0, 0));
    ek1960(&rig, |sim| sim.set_input(29, false));
    rig.step();
    assert_eq!(rig.edges(STOP), (1, 0));
}

// -- commands --

#[test]
fn an_output_command_is_carried_by_the_next_exchange() {
    let mut rig = running();
    let id = rig.send("SafetyAck", Value::Digital(true));
    rig.step();
    assert_eq!(rig.outcome(id), None);
    assert!(!ek1960(&rig, |sim| sim.output(ACK)));
    rig.step();
    assert_eq!(rig.outcome(id), Some(Outcome::Applied));
    assert!(ek1960(&rig, |sim| sim.output(ACK)));
    assert!(digital(&rig, "SafetyAck"));
}

#[test]
fn an_output_switched_off_goes_off_and_leaves_the_other_outputs_on() {
    let mut rig = running();
    for output in ["SafetyReset", "SafetyAck"] {
        assert_eq!(rig.command(output, Value::Digital(true)), Some(Outcome::Applied));
    }
    assert_eq!(rig.command("SafetyAck", Value::Digital(false)), Some(Outcome::Applied));
    assert_eq!([RESET, ACK].map(|channel| ek1960(&rig, |sim| sim.output(channel))), [true, false]);
}

#[test]
fn another_device_in_its_place_is_a_mismatch_of_the_ring() {
    let ring = ring![SimTerminal::new("EK1100"), SimTerminal::new("EL2008"), SimTerminal::new("EL2008")];
    let rig = Rig::new(config(SAFETY), ring);
    let mismatches = &rig.port.description.ring_mismatches;
    assert!(mismatches.iter().any(|mismatch| mismatch.starts_with("position 1")), "{mismatches:?}");
}

#[test]
fn a_command_to_an_input_or_a_block_is_refused_as_read_only() {
    let mut rig = running();
    for name in ["SafetyActive", "SafetyActive.at_stop", "FB_EStop_S11", "FB_EStop_S11.at_stop"] {
        assert_eq!(
            rig.command(name, Value::Digital(true)),
            Some(Outcome::Rejected(Reason::ReadOnly)),
            "{name}"
        );
    }
}

#[test]
fn a_command_of_another_value_kind_is_refused() {
    let mut rig = running();
    assert_eq!(
        rig.command("SafetyAck", Value::whole(1)),
        Some(Outcome::Rejected(Reason::WrongValueKind))
    );
}

// -- function blocks --

#[test]
fn a_function_sets_a_terminal_output_off_in_the_period_an_ek1960_input_reads_low() {
    let mut rig = running();
    assert_eq!(rig.command("Lamp", Value::Digital(true)), Some(Outcome::Applied));
    assert_eq!(rig.sim.outputs(LAMPS), [0x01]);

    ek1960(&rig, |sim| sim.set_input(TRIGGER, false));
    rig.step();
    assert_eq!(rig.reading("Lamp").value, Value::Digital(false));
    rig.step();
    assert_eq!(rig.sim.outputs(LAMPS), [0x00]);
    assert_eq!(rig.command("Lamp", Value::Digital(true)), Some(Outcome::Applied));
    rig.step();
    assert_eq!(rig.sim.outputs(LAMPS), [0x00]);
}

// -- invariant, not a behaviour: the device's period code doesn't allocate --

#[test]
fn periods_with_a_stop_latch_commands_and_a_bus_failure_dont_allocate() {
    let mut rig = running();
    let mut allocations = 0;
    for period in 0..300_u32 {
        match period {
            50 => {
                rig.send("SafetyAck", Value::Digital(true));
            }
            100 => ek1960(&rig, |sim| {
                sim.set_block(LIGHT_CURTAIN, SAFE, 1);
                sim.set_input(TRIGGER, false);
            }),
            150 => ek1960(&rig, |sim| {
                sim.set_block(LIGHT_CURTAIN, RUN, 0);
                sim.set_input(TRIGGER, true);
            }),
            200 => ek1960(&rig, |sim| sim.set_input(TRIGGER, false)),
            _ => {}
        }
        rig.sim.set_failing(period % 97 == 96);
        allocations += rig.step_counting_allocations();
    }
    assert_eq!(allocations, 0);
    assert_eq!(rig.edges(STOP), (2, 1));
}
