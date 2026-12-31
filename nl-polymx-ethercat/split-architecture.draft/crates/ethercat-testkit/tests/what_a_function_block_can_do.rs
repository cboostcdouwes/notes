//! What a function block can do in a machine, on one device with inputs and outputs, a few virtual
//! signals and the simplest axis. Each other test of a function block is about that block's own
//! logic. What a block does with [`Io::ask_for_start_state`] is with the loss of control, in the
//! machine file's `control_lost.rs`.
//!
//! [`Io::ask_for_start_state`]: ethercat_realtime::Io::ask_for_start_state

mod common;

use common::simplest_drive::{self, Drive, Driver, PERIOD};
use ethercat_port::axis_part::{MOVE_END, MOVE_SPEED, POSITION, REFERENCED, SPEED};
use ethercat_port::{AxisCommand, Direction, Limits, Outcome, Quantity, Reason, Value};
use ethercat_realtime::{
    ABORT_NO_OBJECT, Axis, AxisReading, Binder, Config, Device, DeviceIo, Factory, Identity, Io, Local, Output,
    Refusal, Scale, Signal, SimDevice,
};
use ethercat_testkit::{Rig, ring};
use proptest::prelude::*;
use std::collections::HashMap;
use std::num::NonZeroI32;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

// -- the machine --

const LEVEL: &str = "Level";
const LENGTH: &str = "Length";
const VALVE: &str = "Valve";
const POWER: &str = "Power";
const COUNT: &str = "Count";
const FLAG: &str = "Flag";
const NUMBER: &str = "Number";
const AMOUNT: &str = "Amount";
const AXIS: &str = "Table";

/// The device: a level and a number in, a level and two numbers out.
#[derive(Clone, Default)]
struct IoDriver {
    valve: bool,
    power: i16,
    count: i64,
}

const IO_MODEL: &str = "IO";
/// Its signals, in the order it declares them.
const IO_SIGNALS: [&str; 5] = [LEVEL, LENGTH, VALVE, POWER, COUNT];

impl Factory for IoDriver {
    type Config = ();
    type Wiring = ();

    fn models(&self) -> Vec<&'static str> {
        vec![IO_MODEL]
    }

    fn bind(&self, _: &str, _: (), binder: &mut Binder<()>) -> Result<Box<dyn Device>, String> {
        let [off, zero] = [Value::Boolean(false), Value::Integer(0)];
        for (entry, (is_output, first)) in
            binder.entries().into_iter().zip([(false, off), (false, zero), (true, off), (true, zero), (true, zero)])
        {
            match is_output {
                true => binder.output(entry, first)?,
                false => binder.input(entry, first)?,
            };
        }
        Ok(Box::new(self.clone()))
    }
}

impl Device for IoDriver {
    fn decode(&mut self, inputs: &[u8], io: &mut DeviceIo) {
        io.set(0, Value::Boolean(inputs[0] != 0));
        io.set(1, Value::Integer(i16::from_le_bytes([inputs[1], inputs[2]]).into()));
        (2..5).for_each(|output| io.touch(output));
    }

    fn apply(&mut self, target: Local, value: Value, io: &mut DeviceIo) -> Result<(), Reason> {
        match target {
            2 => self.valve = value.boolean()?,
            3 => self.power = value.integer()?.try_into().map_err(|_| Reason::OutOfRange)?,
            _ => self.count = value.integer()?,
        }
        io.set(target, value);
        Ok(())
    }

    fn encode(&mut self, outputs: &mut [u8]) {
        outputs[0] = self.valve.into();
        outputs[1..3].copy_from_slice(&self.power.to_le_bytes());
        outputs[3..].copy_from_slice(&self.count.to_le_bytes());
    }
}

#[derive(Default)]
struct SimIo {
    level: bool,
    length: i16,
}

impl SimDevice for SimIo {
    fn identity(&self) -> Identity {
        Identity { name: IO_MODEL.into(), vendor: 1, product: 2, revision: 1 }
    }

    fn image_sizes(&self) -> (usize, usize) {
        (3, 11)
    }

    fn sdo_read(&mut self, _index: u16, _sub: u8) -> Result<Vec<u8>, u32> {
        Err(ABORT_NO_OBJECT)
    }

    fn exchange(&mut self, _outputs: &[u8], inputs: &mut [u8], _period: Duration) {
        inputs[0] = self.level.into();
        inputs[1..].copy_from_slice(&self.length.to_le_bytes());
    }
}

/// How many of the device's and of the drive's own there are in each unit.
const PER_MM: i32 = 10;
const PER_VOLT: i32 = 10;
const PER_AXIS_MM: i32 = 10_000;

/// Those of the virtual number.
const NUMBERS: Limits = Limits { min: Some(0.0), max: Some(100_000.0) };

/// Both ends of the axis's travel, in its unit.
const TRAVEL: i32 = 500;

fn scale(device: i32, unit: &str) -> Scale {
    Scale::new(NonZeroI32::new(device).unwrap(), unit)
}

fn machine() -> Config {
    let mut config = Config::new("blocks", PERIOD);
    let signals = IO_SIGNALS.map(|name| Signal::new(name, ())).to_vec();
    config.device(0, IO_MODEL, IoDriver::default(), (), signals);
    config.device(1, simplest_drive::MODEL, Driver::default(), (), vec![Signal::new(AXIS, ())]);
    config.virtual_signal(FLAG, false).client_writable();
    let number = config.virtual_signal(NUMBER, 0).client_writable();
    config.limit(number, Quantity::Value, NUMBERS);
    config.virtual_signal(AMOUNT, 0.0).client_writable();

    let length = config.float_input(LENGTH);
    config.convert(length, scale(PER_MM, "mm"));
    let power = config.float_output(POWER);
    config.convert(power, scale(PER_VOLT, "V"));
    config.limit(power, Quantity::Value, Limits::between(0, 5));
    let axis = config.axis(AXIS);
    config.convert(axis, scale(PER_AXIS_MM, "mm"));
    config.limit(axis, Quantity::Position, Limits::between(-TRAVEL, TRAVEL));
    for quantity in [Quantity::Speed, Quantity::Acceleration] {
        config.limit(axis, quantity, Limits::between(1, 100));
    }
    config
}

fn move_speed() -> String {
    format!("{AXIS}.{MOVE_SPEED}")
}

/// In control, with the axis switched on.
fn started(config: Config) -> Rig {
    let mut rig = Rig::new(config, ring![SimIo::default(), Drive::default()]);
    rig.steps(2);
    assert_eq!(commanded(&mut rig, AxisCommand::Enable), Some(Outcome::Applied));
    rig
}

fn commanded(rig: &mut Rig, command: AxisCommand) -> Option<Outcome> {
    rig.command(AXIS, Value::AxisCommand(command))
}

fn move_to(position: i32) -> AxisCommand {
    AxisCommand::MoveTo { position: position.into(), direction: None }
}

// -- it sets and commands --

/// Everything a block can set.
#[derive(Clone, Copy)]
struct Handles {
    valve: Output,
    power: Output<f64>,
    count: Output<i64>,
    flag: Output,
    number: Output<i64>,
    amount: Output<f64>,
    move_speed: Output<f64>,
    axis: Axis,
}

impl Handles {
    fn of(config: &mut Config) -> Handles {
        Handles {
            valve: config.output(VALVE),
            power: config.float_output(POWER),
            count: config.integer_output(COUNT),
            flag: config.output(FLAG),
            number: config.integer_output(NUMBER),
            amount: config.float_output(AMOUNT),
            move_speed: config.float_output(&move_speed()),
            axis: config.axis(AXIS),
        }
    }

    fn set(&self, io: &Io, name: &str, value: Value) -> Result<(), Reason> {
        match name {
            VALVE => Ok(io.set(self.valve, value.boolean()?)),
            POWER => io.set(self.power, value.float()?),
            COUNT => io.set(self.count, value.integer()?),
            FLAG => Ok(io.set(self.flag, value.boolean()?)),
            NUMBER => io.set(self.number, value.integer()?),
            AMOUNT => io.set(self.amount, value.float()?),
            AXIS => io.set(self.axis, value.axis_command()?),
            _ => io.set(self.move_speed, value.float()?),
        }
    }
}

/// A value to set a signal to, or a command to the axis.
#[derive(Debug, Clone)]
struct Asked {
    name: String,
    value: Value,
    /// The exchange of that period fails.
    fails: bool,
}

fn asked() -> impl Strategy<Value = Asked> {
    let level = || any::<bool>().prop_map(Value::Boolean);
    // As fine as the device resolves them, within the limits and beyond, and what is no number.
    let float = || {
        prop_oneof![
            8 => (-200..1200).prop_map(|tenths| f64::from(tenths) / 10.0),
            1 => prop::sample::select(vec![f64::NAN, f64::INFINITY, f64::MAX]),
        ]
    };
    let amount = || float().prop_map(|amount| Value::Float(Some(amount)));
    let position = || prop_oneof![8 => (-TRAVEL - 50..TRAVEL + 50).prop_map(f64::from), 1 => Just(f64::NAN)];
    let direction = prop_oneof![6 => Just(None), 1 => Just(Some(Direction::Positive))];
    let command = prop_oneof![
        3 => Just(AxisCommand::Enable),
        2 => prop::sample::select(AxisCommand::ONE_OF_EACH.to_vec()),
        3 => (position(), direction).prop_map(|(position, direction)| AxisCommand::MoveTo { position, direction }),
        3 => position().prop_map(|distance| AxisCommand::MoveBy { distance }),
    ];
    let to = |name: &str, value: BoxedStrategy<Value>| (Just(name.to_owned()), value, Just(false));
    // While exchanges fail an output is what a block sets it to, which `control_lost.rs` holds.
    let to_the_axis = (Just(AXIS.to_owned()), command.prop_map(Value::AxisCommand), prop::bool::weighted(0.2));
    prop_oneof![
        1 => to(VALVE, level().boxed()),
        2 => to(POWER, amount().boxed()),
        1 => to(COUNT, any::<i64>().prop_map(Value::Integer).boxed()),
        1 => to(FLAG, level().boxed()),
        2 => to(NUMBER, prop_oneof![-100..100i64, 99_900..100_100i64].prop_map(Value::Integer).boxed()),
        1 => to(AMOUNT, amount().boxed()),
        2 => to(&move_speed(), amount().boxed()),
        10 => to_the_axis,
    ]
    .prop_map(|(name, value, fails)| Asked { name, value, fails })
}

/// What a test shares with the blocks of [`Asking`].
#[derive(Clone, Default)]
struct Shared {
    to_set: Arc<Mutex<Option<Asked>>>,
    answer: Arc<Mutex<Option<Result<(), Reason>>>>,
    looked_at: Arc<AtomicUsize>,
}

/// The machine with a block that sets what it is asked to, and one that looks at every command.
struct Asking {
    rig: Rig,
    shared: Shared,
}

impl Asking {
    fn new() -> Asking {
        let shared = Shared::default();
        let mut config = machine();
        let handles = Handles::of(&mut config);
        let (sets, looks) = (shared.clone(), shared.clone());
        config.on_cycle("Sets", move |io| {
            if let Some(asked) = sets.to_set.lock().unwrap().take() {
                *sets.answer.lock().unwrap() = Some(handles.set(io, &asked.name, asked.value));
            }
        });
        config.on_command("Looks", move |_, _| {
            looks.looked_at.fetch_add(1, Ordering::Relaxed);
            Ok(())
        });
        let rig = started(config);
        shared.looked_at.store(0, Ordering::Relaxed);
        Asking { rig, shared }
    }

    /// One period, whose exchange fails or not, and one that carries what was accepted.
    fn two_periods(&mut self, fails: bool) {
        self.rig.sim.set_failing(fails);
        self.rig.step();
        self.rig.sim.set_failing(false);
        self.rig.step();
    }

    fn by_a_client(&mut self, asked: &Asked) -> Result<(), Reason> {
        let id = self.rig.send(&asked.name, asked.value);
        self.two_periods(asked.fails);
        match self.rig.outcome(id).expect("an exchange carried it") {
            Outcome::Applied => Ok(()),
            Outcome::Rejected(why) => Err(why),
        }
    }

    fn by_the_block(&mut self, asked: &Asked) -> Result<(), Reason> {
        *self.shared.to_set.lock().unwrap() = Some(asked.clone());
        self.two_periods(asked.fails);
        self.shared.answer.lock().unwrap().take().expect("the block ran")
    }

    fn sent_to_the_devices(&self) -> [Vec<u8>; 2] {
        [0, 1].map(|position| self.rig.sim.outputs(position))
    }
}

proptest! {
    /// Two machines go through the same: in one a client asks, in the other the block sets.
    #[test]
    fn a_block_gets_the_answer_a_client_gets_with_the_same_effect_and_no_block_looks_at_what_it_sets(
        history in prop::collection::vec((asked(), prop_oneof![5 => Just(0), 1 => 0..1500usize]), 1..30)
    ) {
        let (mut client, mut block) = (Asking::new(), Asking::new());
        for (sent, (asked, then_wait)) in (1..).zip(history) {
            let answer = block.by_the_block(&asked);
            prop_assert_eq!(answer, client.by_a_client(&asked), "the block's and the client's answer to {:?}", asked);
            if answer.is_ok() && asked.name != AXIS {
                prop_assert_eq!(block.rig.reading(&asked.name).value, asked.value);
            }
            for asking in [&mut client, &mut block] {
                asking.rig.steps(then_wait);
            }
            let readings = [&client, &block].map(|asking| asking.rig.state.as_ref().unwrap().readings.clone());
            prop_assert_eq!(&readings[0], &readings[1], "after {:?}", asked);
            prop_assert_eq!(client.sent_to_the_devices(), block.sent_to_the_devices(), "after {:?}", asked);
            let looked_at = [&client, &block].map(|asking| asking.shared.looked_at.load(Ordering::Relaxed));
            prop_assert_eq!(looked_at[1], 0);
            prop_assert!(looked_at[0] <= sent);
        }
    }
}

// -- it reads --

/// What a block read in one period.
#[derive(Debug, Clone, Copy)]
struct Seen {
    level: Option<bool>,
    length: Option<f64>,
    /// By the names of the signals.
    outputs: [(&'static str, Value); 5],
    move_speed: f64,
    axis: Option<AxisReading<f64>>,
}

proptest! {
    /// Per period the inputs, whether its exchange fails, and what a client asks.
    #[test]
    fn a_block_reads_what_the_periods_exchange_carried_or_nothing_and_what_was_set_last_in_every_period(
        history in prop::collection::vec((any::<(bool, i16)>(), prop::bool::weighted(0.2), asked()), 1..40)
    ) {
        let mut config = machine();
        let handles = Handles::of(&mut config);
        let (level, length) = (config.input(LEVEL), config.float_input(LENGTH));
        let seen = Arc::new(Mutex::new(None));
        let told = seen.clone();
        config.on_cycle("Reads", move |io| {
            let outputs = [
                (VALVE, Value::Boolean(io.read(handles.valve))),
                (POWER, Value::Float(Some(io.read(handles.power)))),
                (COUNT, Value::Integer(io.read(handles.count))),
                (FLAG, Value::Boolean(io.read(handles.flag))),
                (NUMBER, Value::Integer(io.read(handles.number))),
            ];
            *told.lock().unwrap() = Some(Seen {
                level: io.read(level),
                length: io.read(length),
                outputs,
                move_speed: io.read(handles.move_speed),
                axis: io.read(handles.axis),
            });
        });
        let mut rig = started(config);
        for ((on, counts), fails, asked) in history {
            rig.sim.with_device::<SimIo, _>(0, |device| (device.level, device.length) = (on, counts));
            rig.sim.set_failing(fails);
            rig.send(&asked.name, asked.value);
            rig.step();
            let seen: Seen = seen.lock().unwrap().take().expect("the block runs in every period");

            let carried = !fails;
            prop_assert_eq!(seen.level, carried.then_some(on));
            prop_assert_eq!(seen.length, carried.then_some(f64::from(counts) / f64::from(PER_MM)));
            for (name, value) in seen.outputs {
                prop_assert_eq!(value, rig.reading(name).value, "{}", name);
            }
            prop_assert_eq!(Value::Float(Some(seen.move_speed)), rig.reading(&move_speed()).value);
            prop_assert_eq!(seen.axis.is_some(), carried);
            if let Some(axis) = seen.axis {
                let part = |part: &str| rig.reading(&format!("{AXIS}.{part}")).value;
                let stands_at = rig.sim.with_device::<Drive, _>(1, |drive| drive.position);
                prop_assert_eq!(axis.position, f64::from(stands_at) / f64::from(PER_AXIS_MM));
                prop_assert_eq!(Value::Axis(axis.state), rig.reading(AXIS).value);
                let amounts = [Some(axis.position), Some(axis.speed), axis.target].map(Value::Float);
                prop_assert_eq!(amounts, [POSITION, SPEED, MOVE_END].map(part));
                prop_assert_eq!(Value::Boolean(axis.referenced), part(REFERENCED));
            }
        }
    }
}

/// Whichever of the two came first: the unit is the signal's and not the handle's.
#[test]
fn a_block_sets_and_reads_a_signal_in_its_unit_also_by_a_handle_from_before_its_scale() {
    let mut config = Config::new("blocks", PERIOD);
    config.device(0, IO_MODEL, IoDriver::default(), (), IO_SIGNALS.map(|name| Signal::new(name, ())).to_vec());
    let before = config.float_output(POWER);
    config.convert(before, scale(PER_VOLT, "V"));
    let after = config.float_output(POWER);
    let seen = config.virtual_signal(AMOUNT, 0.0).read_only();
    config.on_cycle("Both", move |io| {
        io.set(before, 1.5).unwrap();
        io.set(seen, io.read(after)).unwrap();
    });
    let mut rig = Rig::new(config, ring![SimIo::default()]);
    rig.steps(2);
    assert_eq!(rig.reading(AMOUNT).value, Value::Float(Some(1.5)));
    assert_eq!(rig.sim.outputs(0)[1..3], [15, 0]);
}

// -- it stops an axis, and reads where a move ends --

#[test]
fn a_block_that_stops_an_axis_does_so_with_the_next_exchange_and_holds_it_against_a_clients_move() {
    let mut config = machine();
    let (level, axis) = (config.input(LEVEL), config.axis(AXIS));
    config.on_cycle("Stops", move |io| {
        if io.read(level) == Some(true) {
            io.stop(axis);
        }
    });
    let mut rig = started(config);
    let speed = |rig: &Rig| rig.sim.with_device::<Drive, _>(1, |drive| drive.speed);
    commanded(&mut rig, move_to(TRAVEL));
    rig.steps(5);
    assert_eq!(speed(&rig), simplest_drive::SPEED);

    rig.sim.with_device::<SimIo, _>(0, |device| device.level = true);
    rig.steps(2);
    assert_eq!(speed(&rig), simplest_drive::SPEED - 1);
    rig.send(AXIS, Value::AxisCommand(move_to(-TRAVEL)));
    rig.steps(5);
    assert_eq!(speed(&rig), simplest_drive::SPEED - 6);
}

/// The end of a move by a distance is that far from where the last move ends, or from where the
/// axis stands where none does.
#[test]
fn a_block_reads_where_the_last_move_the_axis_accepted_ends() {
    let mut config = machine();
    let axis = config.axis(AXIS);
    let ends = Arc::new(Mutex::new(None));
    let told = ends.clone();
    config.on_cycle("Reads", move |io| *told.lock().unwrap() = io.read(axis).and_then(|axis| axis.target));
    let mut rig = started(config);
    let by = |distance: f64| AxisCommand::MoveBy { distance };
    let ends_after = |rig: &mut Rig, command| {
        assert_eq!(commanded(rig, command), Some(Outcome::Applied));
        *ends.lock().unwrap()
    };
    let stands_at =
        |rig: &Rig| f64::from(rig.sim.with_device::<Drive, _>(1, |drive| drive.position)) / f64::from(PER_AXIS_MM);
    assert_eq!(ends_after(&mut rig, by(2.5)), Some(2.5));
    assert_eq!(ends_after(&mut rig, move_to(300)), Some(300.0));
    assert_ne!(stands_at(&rig), 300.0);
    assert_eq!(ends_after(&mut rig, by(-2.5)), Some(297.5));
    assert_eq!(ends_after(&mut rig, AxisCommand::Stop), None);
    rig.steps(simplest_drive::SPEED as usize);
    let stood_at = stands_at(&rig);
    assert_ne!(stood_at, 297.5);
    assert_eq!(ends_after(&mut rig, by(1.0)), Some(stood_at + 1.0));
}

// -- it waits --

/// The sequence keeps something that only one thread can have, so its future is not `Send`.
#[test]
fn a_sequence_runs_from_wait_to_wait_one_poll_per_period_and_ends() {
    let mut config = machine();
    let (level, valve) = (config.input(LEVEL), config.output(VALVE));
    config.sequence("Blink", async move |io| {
        let on = Rc::new(true);
        io.until(|io| io.read(level) == Some(true)).await;
        io.set(valve, *on);
        io.wait_cycles(3).await;
        io.set(valve, !*on);
    });
    let mut rig = Rig::new(config, ring![SimIo::default(), Drive::default()]);
    rig.sim.record();
    rig.steps(3);
    rig.sim.with_device::<SimIo, _>(0, |device| device.level = true);
    rig.steps(8);
    let images = rig.sim.recorded();
    let on: Vec<usize> = (0..images.len()).filter(|&exchange| images[exchange][0][0] != 0).collect();
    // The level shows in the fourth exchange; the image set in that period goes out in the fifth.
    assert_eq!(on, [4, 5, 6]);
}

// -- it refuses a command or lets it through, and the order in a period --

#[derive(Debug, Clone, Copy)]
enum Does {
    Set(i64),
    /// To what the number is by then.
    Add(i64),
}

/// A function block about one number.
#[derive(Debug, Clone, Copy)]
enum Block {
    /// At every command sets the number, where it has one to set, and then refuses the command
    /// or not.
    OnCommand { sets: Option<i64>, refuses: bool },
    /// In every so many periods, as a function or as a sequence.
    OnCycle { every: u64, does: Does, as_a_sequence: bool },
}

const WHY: &str = "refused by the test's block";

fn name(block: usize) -> String {
    format!("Block{block}")
}

fn add(config: &mut Config, block: usize, what: Block, number: Output<i64>) {
    let name = name(block);
    let (every, does, as_a_sequence) = match what {
        Block::OnCycle { every, does, as_a_sequence } => (every, does, as_a_sequence),
        Block::OnCommand { sets, refuses } => {
            return config.on_command(&name, move |io, _| {
                if let Some(value) = sets {
                    io.set(number, value).unwrap();
                }
                if refuses { Err(Refusal(WHY)) } else { Ok(()) }
            });
        }
    };
    match as_a_sequence {
        true => config.sequence(&name, async move |io| {
            loop {
                io.until(|io| io.period() % every == 0).await;
                let now = io.read(number);
                io.set(number, does.to(now)).unwrap();
                io.next_cycle().await;
            }
        }),
        false => config.on_cycle(&name, move |io| {
            if io.period() % every == 0 {
                io.set(number, does.to(io.read(number))).unwrap();
            }
        }),
    }
}

impl Does {
    fn to(self, number: i64) -> i64 {
        match self {
            Does::Set(value) => value,
            Does::Add(more) => number + more,
        }
    }
}

/// What a command makes of the number, and its answer.
fn command(blocks: &[Block], number: &mut i64, sent: Value) -> Result<(), Reason> {
    let Value::Integer(value) = sent else {
        return Err(Reason::WrongValueKind);
    };
    for (function, block) in (0..).zip(blocks) {
        if let Block::OnCommand { sets, refuses } = block {
            *number = sets.unwrap_or(*number);
            if *refuses {
                return Err(Reason::Refused { function, why: WHY });
            }
        }
    }
    *number = value;
    Ok(())
}

fn blocks() -> impl Strategy<Value = Vec<Block>> {
    let does = prop_oneof![(0..1000i64).prop_map(Does::Set), (1..100i64).prop_map(Does::Add)];
    let block = prop_oneof![
        2 => (prop::option::of(0..1000i64), prop::bool::weighted(0.2))
            .prop_map(|(sets, refuses)| Block::OnCommand { sets, refuses }),
        3 => (1..4u64, does, any::<bool>())
            .prop_map(|(every, does, as_a_sequence)| Block::OnCycle { every, does, as_a_sequence }),
    ];
    prop::collection::vec(block, 0..5)
}

/// Mostly numbers, and now and then a level, which no number takes.
fn sent() -> impl Strategy<Value = Value> {
    prop_oneof![5 => (0..1000i64).prop_map(Value::Integer), 1 => Just(Value::Boolean(true))]
}

proptest! {
    /// The number is a device's or a virtual one. Per period the commands sent to it.
    #[test]
    fn a_command_passes_every_block_before_it_is_applied_and_the_blocks_of_the_period_have_the_last_word(
        blocks in blocks(),
        of_the_device in any::<bool>(),
        history in prop::collection::vec(prop::collection::vec(sent(), 0..4), 1..20),
    ) {
        let mut config = machine();
        let target = if of_the_device { COUNT } else { NUMBER };
        let number = config.integer_output(target);
        for (index, block) in blocks.iter().enumerate() {
            add(&mut config, index, *block, number);
        }
        let mut rig = Rig::new(config, ring![SimIo::default(), Drive::default()]);

        let mut value = 0;
        let mut outcomes = HashMap::new();
        let mut changes = Vec::new();
        // The devices take commands from the second period on.
        for (period, commands) in (1u64..).zip([Vec::new()].into_iter().chain(history)) {
            let before = value;
            let ids: Vec<_> = commands.iter().map(|sent| rig.send(target, *sent)).collect();
            rig.step();
            for (id, sent) in ids.into_iter().zip(commands) {
                let outcome = match command(&blocks, &mut value, sent) {
                    // The next exchange carries it to the device.
                    Ok(()) => (Outcome::Applied, period + u64::from(of_the_device)),
                    Err(why) => (Outcome::Rejected(why), period),
                };
                outcomes.insert(id, outcome);
            }
            for block in &blocks {
                if let Block::OnCycle { every, does, .. } = block
                    && period % every == 0
                {
                    value = does.to(value);
                }
            }
            prop_assert_eq!(rig.reading(target).value, Value::Integer(value), "in period {}", period);
            if of_the_device {
                let carried = &rig.sim.outputs(0)[3..];
                prop_assert_eq!(carried, before.to_le_bytes(), "on the wire in period {}", period);
            }
            if value != before {
                changes.push(Value::Integer(value));
            }
            prop_assert_eq!(rig.changes(target), &changes[..], "one event for each period that changed the number");
        }
        rig.step();
        prop_assert_eq!(&rig.outcomes, &outcomes, "the outcome of each command, with its period");
    }
}
