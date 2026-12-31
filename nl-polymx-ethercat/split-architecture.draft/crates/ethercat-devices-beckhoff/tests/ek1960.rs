//! The EK1960 driver on a simulated ring, through the cycle: the safety project's mapping read
//! at startup, the refused machine files, what the signals read, and what a stop latches.

use ethercat_devices_beckhoff::{BLOCK_DIAGNOSIS, Ek1960Factory, SimEk1960, SimTerminal, Terminals};
use ethercat_machine_file::Families;
use ethercat_port::{Outcome, Value};
use ethercat_realtime::{Config, RealtimeConfig, SimBus, SimHandle, StartError, build};
use ethercat_testkit::{CountingAllocator, Rig, SimDevice, ring};
use proptest::prelude::*;
use rstest::rstest;

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

const SAFETY: &str = include_str!("machines/safety.toml");
const EK1960: u16 = 1;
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

fn families() -> Families {
    Families::new().family(Terminals).family(Ek1960Factory)
}

/// The configuration a machine file gives with the test's device models.
fn config(machine: &str) -> Config {
    ethercat_machine_file::config(machine, &families()).expect("the machine file loads")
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

/// A safety project that maps `instead` where the machine file's maps `entry` is refused, naming the
/// device and what differs: the object, and of a block's entry the block. An entry counts with its
/// unused bits.
#[rstest]
#[case::fewer_inputs(0xF688_0028, &[0xF688_0020], &["0xF688"])]
#[case::more_inputs(0xF688_0028, &[0xF688_0030], &["0xF688"])]
#[case::no_inputs(0xF688_0028, &[], &["0xF688"])]
#[case::the_inputs_twice(0xF688_0028, &[0xF688_0028, 0xF688_0028], &["0xF688"])]
#[case::fewer_outputs(0xF788_0008, &[0xF788_0004], &["0xF788"])]
#[case::more_outputs(0xF788_0008, &[0xF788_0010], &["0xF788"])]
#[case::no_outputs(0xF788_0008, &[], &["0xF788"])]
#[case::the_outputs_twice(0xF788_0008, &[0xF788_0008, 0xF788_0008], &["0xF788"])]
#[case::no_state_of_a_block(0xF188_1408, &[], &["FB_LightCurtain", "0xF188:14"])]
#[case::no_diagnosis_of_a_block(0xF18C_1410, &[], &["FB_LightCurtain", "0xF18C:14"])]
#[case::a_state_twice(0xF188_1408, &[0xF188_1408, 0xF188_1408], &["FB_LightCurtain", "0xF188:14"])]
#[case::a_state_of_16_bits(0xF188_1408, &[0xF188_1410], &["FB_LightCurtain", "0xF188:14"])]
#[case::a_diagnosis_of_8_bits(0xF18C_1410, &[0xF18C_1408], &["FB_LightCurtain", "0xF18C:14"])]
fn a_safety_project_that_maps_something_else_stops_the_start_naming_what_differs(
    #[case] entry: u32,
    #[case] instead: &[u32],
    #[case] named: &[&str],
) {
    let mapped = |entries: &[u32]| -> Vec<u32> {
        entries.iter().flat_map(|own| if *own == entry { instead.to_vec() } else { vec![*own] }).collect()
    };
    let (error, _) = refused(SAFETY, |sim| {
        sim.set_mapping(&[(0x1BF0, &mapped(&ENTRIES))], &[(0x17F0, &mapped(&[0xF788_0008]))]);
    });
    let StartError::Bus(message) = error else {
        panic!("expected a bus error, got {error:?}");
    };
    assert!(message.contains(&format!("position {EK1960}")), "{message}");
    named.iter().for_each(|named| assert!(message.contains(named), "{named} in {message}"));
}

// -- machine file errors, before the bus is touched --

#[rstest]
#[case::an_input_beyond_the_declared_count(SAFETY.replace("channel = 32", "channel = 40"))]
#[case::an_output_beyond_the_declared_count(SAFETY.replace("channel = 7", "channel = 8"))]
#[case::two_inputs_on_one_channel(SAFETY.replace("channel = 29", "channel = 0"))]
#[case::two_outputs_on_one_channel(SAFETY.replace("channel = 7", "channel = 0"))]
#[case::more_inputs_than_an_image_has(SAFETY.replace("inputs = 40", "inputs = 65"))]
#[case::more_outputs_than_an_image_has(SAFETY.replace("outputs = 8", "outputs = 33"))]
#[case::an_entry_that_is_not_written_as_one(SAFETY.replace("0xF188:0F", "F188:0F"))]
#[case::an_entry_of_two_blocks(SAFETY.replace("0xF188:14", "0xF188:0F"))]
#[case::a_block_without_its_diagnosis(SAFETY.replace("diag = \"0xF18C:0F\"", ""))]
#[case::a_block_that_is_an_output(SAFETY.replace("[signal.FB_EStop_S11]", "[signal.FB_EStop_S11]\noutput = true"))]
#[case::a_stop_trigger_that_is_an_output(stop_trigger_on("SafetyAck"))]
#[case::a_stop_trigger_that_is_a_block(stop_trigger_on("FB_EStop_S11"))]
#[case::a_stop_trigger_of_another_device(stop_trigger_on("Lamp"))]
#[case::a_second_stop_trigger(SAFETY.replace("channel = 29", "channel = 29\nstop_trigger = true"))]
#[case::an_unknown_key_of_a_signal(SAFETY.replace("channel = 32", "channel = 32\nlatched = true"))]
#[case::an_unknown_key_of_the_device(SAFETY.replace("outputs = 8", "outputs = 8\nblocks = 2"))]
fn a_machine_file_the_controller_cannot_run_is_refused_before_the_bus_is_touched(#[case] machine: String) {
    let (error, sim) = refused(&machine, |_| ());
    assert!(matches!(error, StartError::Config(_)), "{error:?}");
    assert_eq!(sim.with_device::<SimEk1960, _>(EK1960, |sim| sim.sdo_reads()), 0);
}

// -- the copies a stop latches --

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
