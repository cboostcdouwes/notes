//! The EK1960 driver on a simulated ring, through the cycle: the safety project's mapping read
//! at startup, standard signals, function blocks, the stop latch, a function gating a terminal
//! output on a safety bit, and a bus failure.

use ethercat_devices_beckhoff::{BLOCK_DIAGNOSIS, Ek1960Factory, SimEk1960, SimTerminal, Terminals};
use ethercat_machine_file::Families;
use ethercat_port::{Outcome, Reason, Value};
use ethercat_realtime::{Config, RealtimeConfig, SimBus, SimHandle, StartError, build};
use ethercat_testkit::{CountingAllocator, Rig, SimDevice, ring};
use proptest::prelude::*;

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
const DOOR_LOCKED: u8 = 29;
const LOCK_FAULT: u8 = 32;
const ACK: u8 = 7;
const RESET: u8 = 0;

const RUN: u8 = 1;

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
    ring![SimTerminal::new("EK1100"), controller, SimTerminal::new("EL2008")]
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
    let error = build(config, bus, &RealtimeConfig::default()).err().expect("the start fails");
    (error, sim)
}

/// The test machine with `stop_trigger` moved from SafetyActive to `signal`.
fn stop_trigger_on(signal: &str) -> String {
    SAFETY
        .replace("stop_trigger = true\n", "")
        .replace(&format!("[signal.{signal}]\n"), &format!("[signal.{signal}]\nstop_trigger = true\n"))
}

fn digital(rig: &Rig, name: &str) -> bool {
    rig.reading(name).value == Value::Boolean(true)
}

// -- startup: the safety project's mapping against the machine file --

#[test]
fn the_rigs_v5_door_lock_fault_on_bit_32_reaches_its_channel() {
    let mut rig = started_on(SAFETY, |sim| {
        sim.set_input(TRIGGER, true);
        sim.set_input(DOOR_LOCKED, true);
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
    assert!(rig.sim.sdo_writes().iter().all(|(position, ..)| *position != EK1960));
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
            &[(0x1BF0, &[0xF688_0028, 0xF188_0F08, 0xF18C_0F10, 0xF188_1408, 0xF18C_1410])],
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
    assert_eq!(sim.with_device::<SimEk1960, _>(EK1960, |sim| sim.sdo_reads()), 0);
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
    refused_before_the_bus(
        &SAFETY.replace("[signal.SafetyDoorLocked]\n", "[signal.SafetyDoorLocked]\nstop_trigger = true\n"),
    );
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
fn a_signal_with_neither_a_channel_nor_both_block_entries_is_refused_before_the_bus_is_touched() {
    refused_before_the_bus(&SAFETY.replacen("diag = \"0xF18C:0F\"\n", "", 1));
}

#[test]
fn two_signals_on_one_channel_of_a_direction_are_refused_before_the_bus_is_touched() {
    refused_before_the_bus(&SAFETY.replace("channel = 29", "channel = 0"));
    refused_before_the_bus(&SAFETY.replace("channel = 7", "channel = 0"));
}

// -- what the safety logic sends, and what is kept of a stop --

/// The machine file's standard inputs with their channels, and its blocks with the subindex of
/// their entries.
const INPUTS: [(&str, u8); 3] =
    [("SafetyActive", TRIGGER), ("SafetyDoorLocked", DOOR_LOCKED), ("SafetyLockFault", LOCK_FAULT)];
const BLOCKS: [(&str, u8); 2] = [("FB_EStop_S11", S11), ("FB_LightCurtain", LIGHT_CURTAIN)];

/// Every signal of the two, the state of a block and then its diagnosis.
fn signals() -> Vec<String> {
    let blocks = BLOCKS.iter().flat_map(|(name, _)| [name.to_string(), format!("{name}.{BLOCK_DIAGNOSIS}")]);
    INPUTS.iter().map(|(name, _)| name.to_string()).chain(blocks).collect()
}

/// What the safety logic puts in one exchange: the wire of each of [`INPUTS`], each of [`BLOCKS`].
#[derive(Clone, Copy)]
struct Sent {
    wires: [bool; INPUTS.len()],
    blocks: [(u8, u16); BLOCKS.len()],
}

/// On one line, for a failure to show a period per line.
impl std::fmt::Debug for Sent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "wires {:?}, blocks {:X?}", self.wires, self.blocks)
    }
}

/// How the machine file declares the inputs: which of them is the stop trigger, and which read
/// inverted.
#[derive(Debug, Clone, Copy)]
struct Declared {
    trigger: usize,
    active_low: [bool; INPUTS.len()],
}

impl Declared {
    fn machine(&self) -> String {
        let mut text = stop_trigger_on(INPUTS[self.trigger].0);
        for ((name, _), _) in INPUTS.iter().zip(self.active_low).filter(|(_, active_low)| *active_low) {
            let table = format!("[signal.{name}]\n");
            text = text.replace(&table, &format!("{table}active_low = true\n"));
        }
        text
    }

    /// What each of [`signals`] reads of an exchange.
    fn reads(&self, sent: &Sent) -> Vec<Value> {
        let inputs = sent.wires.iter().zip(self.active_low).map(|(wire, low)| Value::Boolean(*wire != low));
        let blocks = sent.blocks.iter().flat_map(|(state, diagnosis)| [i64::from(*state), i64::from(*diagnosis)]);
        inputs.chain(blocks.map(Value::Integer)).collect()
    }

    fn trigger_is_high(&self, sent: &Sent) -> bool {
        sent.wires[self.trigger] != self.active_low[self.trigger]
    }
}

fn declared() -> impl Strategy<Value = Declared> {
    (0..INPUTS.len(), any::<[bool; INPUTS.len()]>()).prop_map(|(trigger, active_low)| Declared { trigger, active_low })
}

/// The entries of the safety project this server reads: 40 standard inputs, then the state and the
/// diagnosis of each of [`BLOCKS`].
const ENTRIES: [u32; 5] = [0xF688_0028, 0xF188_0F08, 0xF18C_0F10, 0xF188_1408, 0xF18C_1410];

/// The mapping a safety project leaves, per PDO.
#[derive(Clone)]
struct Project(Vec<Vec<u32>>);

impl std::fmt::Debug for Project {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:08X?}", self.0)
    }
}

/// The entries in any order, with any padding before each, cut into PDOs anywhere.
fn project() -> impl Strategy<Value = Project> {
    let entries = ENTRIES.to_vec();
    let around = prop::collection::vec((0..=16u32, any::<bool>()), entries.len());
    (Just(entries).prop_shuffle(), around).prop_map(|(entries, around)| {
        let mut pdos = vec![vec![]];
        for (entry, (padding, cut)) in entries.into_iter().zip(around) {
            if cut {
                pdos.push(vec![]);
            }
            let last = pdos.last_mut().unwrap();
            last.extend((padding > 0).then_some(padding));
            last.push(entry);
        }
        Project(pdos)
    })
}

/// Every period what the logic sends, or `None` for an exchange that fails.
fn history() -> impl Strategy<Value = Vec<Option<Sent>>> {
    let sent = (any::<[bool; INPUTS.len()]>(), any::<[(u8, u16); BLOCKS.len()]>())
        .prop_map(|(wires, blocks)| Sent { wires, blocks });
    prop::collection::vec(prop::option::weighted(0.8, sent), 1..40)
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    /// The stop trigger falls in the exchange that carries it low after one that carried it high;
    /// `at_stop` is what that exchange carried, and `stop` is on while the trigger is low.
    #[test]
    fn every_signal_reads_the_last_exchange_and_its_at_stop_part_the_last_one_the_trigger_fell_in(
        declared in declared(),
        project in project(),
        history in history(),
    ) {
        let pdos: Vec<(u16, &[u32])> = (0x1BF0..).zip(project.0.iter().map(Vec::as_slice)).collect();
        let mut rig = started_on(&declared.machine(), |sim| sim.set_mapping(&pdos, &[(0x17F0, &[0xF788_0008])]));
        let mut exchanged: Vec<(u64, Sent)> = Vec::new();
        for (period, sent) in (1..).zip(history) {
            rig.sim.set_failing(sent.is_none());
            if let Some(sent) = sent {
                ek1960(&rig, |sim| {
                    INPUTS.iter().zip(sent.wires).for_each(|((_, channel), level)| sim.set_input(*channel, level));
                    BLOCKS.iter().zip(sent.blocks).for_each(|((_, sub), (state, diag))| sim.set_block(*sub, state, diag));
                });
                exchanged.push((period, sent));
            }
            prop_assert_eq!(rig.step_counting_allocations(), 0, "allocations in period {}", period);

            let high = |exchange: &(u64, Sent)| declared.trigger_is_high(&exchange.1);
            let last = exchanged.last();
            let fell = exchanged.windows(2).rfind(|two| high(&two[0]) && !high(&two[1])).map(|two| &two[1]);
            for (part, of) in [("", last), (".at_stop", fell)] {
                for (n, name) in signals().iter().enumerate() {
                    let read = rig.reading(&format!("{name}{part}"));
                    prop_assert_eq!(read.fresh_at, of.map(|(at, _)| *at), "{}{} is fresh of, in period {}", name, part, period);
                    let value = match of {
                        Some((_, sent)) => declared.reads(sent)[n],
                        None if n < INPUTS.len() => continue,
                        None => Value::Integer(0),
                    };
                    prop_assert_eq!(read.value, value, "{}{} in period {}", name, part, period);
                }
            }
            let stopped = last.is_some_and(|last| !high(last));
            prop_assert_eq!(digital(&rig, STOP), stopped, "{} in period {}", STOP, period);
        }
    }

    /// The outputs a client switches, in a project with padding before its standard signals.
    #[test]
    fn every_output_is_its_own_bit_of_the_image_wherever_the_project_puts_them(
        padding in 0..=16u32,
        commands in prop::collection::vec((prop::sample::select(vec![("SafetyReset", RESET), ("SafetyAck", ACK)]), any::<bool>()), 1..10),
    ) {
        let entries: Vec<u32> = (padding > 0).then_some(padding).into_iter().chain([0xF788_0008]).collect();
        let mut rig = started_on(SAFETY, |sim| {
            sim.set_mapping(&[(0x1BF0, &ENTRIES)], &[(0x17F0, &entries)]);
        });
        rig.step();
        let mut on = 0u32;
        for ((name, channel), level) in commands {
            prop_assert_eq!(rig.command(name, Value::Boolean(level)), Some(Outcome::Applied));
            let bit = 1 << (padding + u32::from(channel));
            on = if level { on | bit } else { on & !bit };
            let image = rig.sim.outputs(EK1960);
            let image = image.iter().rev().fold(0, |image, byte| image << 8 | u32::from(*byte));
            prop_assert_eq!(image, on, "the outputs, as bits {:b} for {:b}", image, on);
        }
    }
}

// -- commands --

#[test]
fn an_output_command_is_carried_by_the_next_exchange() {
    let mut rig = running();
    let id = rig.send("SafetyAck", Value::Boolean(true));
    rig.step();
    assert_eq!(rig.outcome(id), None);
    assert!(!ek1960(&rig, |sim| sim.output(ACK)));
    rig.step();
    assert_eq!(rig.outcome(id), Some(Outcome::Applied));
    assert!(ek1960(&rig, |sim| sim.output(ACK)));
    assert!(digital(&rig, "SafetyAck"));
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
        assert_eq!(rig.command(name, Value::Boolean(true)), Some(Outcome::Rejected(Reason::ReadOnly)), "{name}");
    }
}

#[test]
fn a_command_of_another_value_kind_is_refused() {
    let mut rig = running();
    assert_eq!(rig.command("SafetyAck", Value::Integer(1)), Some(Outcome::Rejected(Reason::WrongValueKind)));
}

// -- function blocks --

#[test]
fn a_function_sets_a_terminal_output_off_in_the_period_an_ek1960_input_reads_low() {
    let mut rig = running();
    assert_eq!(rig.command("Lamp", Value::Boolean(true)), Some(Outcome::Applied));
    assert_eq!(rig.sim.outputs(LAMPS), [0x01]);

    ek1960(&rig, |sim| sim.set_input(TRIGGER, false));
    rig.step();
    assert_eq!(rig.reading("Lamp").value, Value::Boolean(false));
    rig.step();
    assert_eq!(rig.sim.outputs(LAMPS), [0x00]);
    assert_eq!(rig.command("Lamp", Value::Boolean(true)), Some(Outcome::Applied));
    rig.step();
    assert_eq!(rig.sim.outputs(LAMPS), [0x00]);
}
