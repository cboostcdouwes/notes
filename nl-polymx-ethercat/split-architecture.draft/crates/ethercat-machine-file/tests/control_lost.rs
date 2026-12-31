//! Control of the machine, on the clamp's simulated ring: what the server has the devices do,
//! what it refuses and what it tells while frames fail, a device is missing, the server is late
//! or a function block asks for the start state. [`Rules`] says it for every history.

mod common;

use common::{CLAMP, EL2008, EL4002, Rig, clamp, clamp_ring, devices};
use ethercat_devices_beckhoff::SimTerminal;
use ethercat_port::bus_target::{CONTROL_LOSS, EXCHANGE_FAILED, FAILED_EXCHANGES};
use ethercat_port::{CommandId, NotReached, Outcome, Reason, Value};
use ethercat_realtime::{Config, OUTPUTS_LET_GO_AFTER, RealtimeConfig, StartError, check};
use proptest::prelude::*;
use std::collections::HashMap;
use std::time::Duration;

const ON: Value = Value::Boolean(true);
const OFF: Value = Value::Boolean(false);
const MS: Duration = Duration::from_millis(1);

// -- the machine --

/// After how many of its periods of a millisecond the machine loses control.
const LIMIT: u32 = 50;

/// An output of each sort. The dimmer's limits do not hold the 0 it starts with.
const OUTPUTS: [&str; 3] = ["Lamp", "Light", "Dimmer"];
const AT_THE_START: [Value; 3] = [OFF, Value::Integer(0), Value::Float(Some(0.0))];
/// Two blocks, in the order added: each asks for the start state while its signal is on.
const ASK: [&str; 2] = ["FirstAsks", "SecondAsks"];
/// A block sets the lamp on once when a client writes this signal, also without control.
const SET_LAMP: &str = "SetLamp";
/// On while a block reads that the machine is in control.
const SEEN: &str = "SeenInControl";

fn machine() -> Config {
    let dimmer = "[signal.Dimmer]\ndevice = 3\nchannel = 0\nscale = { unit = \"V\", device = 1000 }\n\
                  limits.value = { min = 1, max = 5 }\n";
    let mut config = devices(&format!("{CLAMP}\n{dimmer}"));
    config.control_lost_after(LIMIT * MS);
    for name in ASK {
        let asks = config.virtual_signal(name, false).client_writable();
        config.on_cycle(name, move |io| {
            if io.read(asks) {
                io.ask_for_start_state();
            }
        });
    }
    let (set_lamp, lamp) = (config.virtual_signal(SET_LAMP, false).client_writable(), config.output("Lamp"));
    config.on_cycle(SET_LAMP, move |io| {
        if io.read(set_lamp) {
            io.set(lamp, true);
            io.set(set_lamp, false);
        }
    });
    let (loss, seen) = (config.integer_input(CONTROL_LOSS), config.virtual_signal(SEEN, false).read_only());
    config.on_cycle(SEEN, move |io| io.set(seen, io.read(loss) == Some(0)));
    config
}

// -- its rules --

#[derive(Debug, Clone, Copy)]
enum Command {
    /// The output of this place in [`OUTPUTS`].
    Output(usize, Value),
    /// The block of this place in [`ASK`].
    Ask(usize, bool),
    SetLamp,
}

/// What must hold after every period, from what came of its exchange and what was commanded.
struct Rules {
    /// The blocks of [`ASK`], as a refusal names them.
    blocks: [NotReached; 2],
    period: u64,
    /// Since the last whole exchange; `None` before the first.
    without_exchange: Option<u32>,
    exchanged: Result<(), NotReached>,
    failed_exchanges: i64,
    last_whole: Option<u64>,
    /// Why there is no control: no whole exchange for too long, which counts first, and a block
    /// that asked in the period before.
    no_exchange: Option<NotReached>,
    asked: Option<NotReached>,
    outputs: [Value; 3],
    /// What the period's exchange carried.
    carried: [Value; 3],
    asks: [bool; 2],
    /// Commands to outputs that no whole exchange has carried yet.
    waiting: Vec<CommandId>,
    outcomes: HashMap<CommandId, (Outcome, u64)>,
}

impl Rules {
    fn new(rig: &Rig) -> Rules {
        Rules {
            blocks: ASK.map(|name| NotReached::AskedFor(rig.function(name))),
            period: 0,
            without_exchange: None,
            exchanged: Ok(()),
            failed_exchanges: 0,
            last_whole: None,
            no_exchange: Some(NotReached::NoExchangeYet),
            asked: None,
            outputs: AT_THE_START,
            carried: AT_THE_START,
            asks: [false; 2],
            waiting: Vec::new(),
            outcomes: HashMap::new(),
        }
    }

    fn not_in_control(&self) -> Option<NotReached> {
        self.no_exchange.or(self.asked)
    }

    /// One period, `late` periods after its time.
    fn period(&mut self, late: u32, exchange: Exchange, commands: &[(CommandId, Command)]) {
        self.period += 1;
        self.look_at_control(1 + late);

        if exchange == Exchange::WholeAfterASetUp {
            self.outputs = AT_THE_START;
        }
        self.carried = self.outputs;
        self.exchanged = exchange.result();
        match self.exchanged {
            Ok(()) => {
                self.without_exchange = Some(0);
                self.last_whole = Some(self.period);
                self.answer_waiting(Outcome::Applied);
            }
            Err(_) => self.failed_exchanges += 1,
        }

        let refuses = self.not_in_control().or(self.exchanged.err());
        for &(id, command) in commands {
            let outcome = match (command, refuses) {
                (Command::Output(..), Some(why)) => Outcome::Rejected(Reason::DevicesNotReached(why)),
                (Command::Output(output, value), None) => {
                    self.outputs[output] = value;
                    self.waiting.push(id);
                    continue;
                }
                (Command::Ask(block, level), _) => {
                    self.asks[block] = level;
                    Outcome::Applied
                }
                (Command::SetLamp, _) => Outcome::Applied,
            };
            self.outcomes.insert(id, (outcome, self.period));
        }
        if commands.iter().any(|(_, command)| matches!(command, Command::SetLamp)) {
            self.outputs[0] = ON;
        }
    }

    /// When one of the two reasons begins, it is a loss of control: the outputs go to their start
    /// values, once, and what waits for an exchange is refused.
    fn look_at_control(&mut self, passed: u32) {
        let before = [self.no_exchange, self.asked];
        self.without_exchange = self.without_exchange.map(|periods| periods + passed);
        let too_long = self.without_exchange.is_none_or(|periods| periods >= LIMIT);
        let cause = before[0].or(self.exchanged.err()).unwrap_or(NotReached::ServerLate);
        self.no_exchange = too_long.then_some(cause);
        self.asked = self.asks.iter().position(|asks| *asks).map(|block| self.blocks[block]);

        if before[0].is_none() && self.no_exchange.is_some() || before[1].is_none() && self.asked.is_some() {
            self.outputs = AT_THE_START;
            self.answer_waiting(Outcome::Rejected(Reason::DevicesNotReached(self.not_in_control().unwrap())));
        }
    }

    fn answer_waiting(&mut self, outcome: Outcome) {
        let period = self.period;
        self.outcomes.extend(self.waiting.drain(..).map(|id| (id, (outcome, period))));
    }
}

// -- a history of it --

#[derive(Debug, Clone, Copy, PartialEq)]
enum Exchange {
    Whole,
    /// The first one of a ring that was set up again.
    WholeAfterASetUp,
    NoFrame,
    /// The device behind the lamp's takes no part.
    LightMissing,
    /// The device that lost its supply takes no part until the ring is set up again.
    SetUpMissing,
}

impl Exchange {
    fn result(self) -> Result<(), NotReached> {
        match self {
            Exchange::Whole | Exchange::WholeAfterASetUp => Ok(()),
            Exchange::NoFrame => Err(NotReached::NoFrame),
            Exchange::LightMissing | Exchange::SetUpMissing => Err(NotReached::DevicesMissing),
        }
    }
}

#[derive(Debug, Clone)]
enum Happens {
    /// So many periods with exchanges like this.
    Periods(u32, Exchange),
    /// The server is late for its next period by so many.
    Late(u32),
    /// The device at `position` is without its supply for `away` periods. The command is sent
    /// once it is back, before the ring is set up again.
    LostSupply { position: u16, away: u32, command: Command },
}

fn commands() -> impl Strategy<Value = Command> {
    prop_oneof![
        any::<bool>().prop_map(|level| Command::Output(0, Value::Boolean(level))),
        (0..=5000i64).prop_map(|counts| Command::Output(1, Value::Integer(counts))),
        // Volts the terminal resolves whole.
        (2..=10).prop_map(|halves| Command::Output(2, Value::Float(Some(f64::from(halves) / 2.0)))),
        (0..ASK.len(), any::<bool>()).prop_map(|(block, level)| Command::Ask(block, level)),
        Just(Command::SetLamp),
    ]
}

fn happens() -> impl Strategy<Value = Happens> {
    // Often around the limit, where it matters.
    let long = || prop_oneof![1..4u32, LIMIT - 3..LIMIT + 3, 1..2 * LIMIT];
    prop_oneof![
        30 => (1..4u32).prop_map(|periods| Happens::Periods(periods, Exchange::Whole)),
        10 => long().prop_map(|periods| Happens::Periods(periods, Exchange::NoFrame)),
        10 => long().prop_map(|periods| Happens::Periods(periods, Exchange::LightMissing)),
        10 => long().prop_map(Happens::Late),
        // Rare, for the many periods it takes.
        1 => (1..=EL4002, long(), commands())
            .prop_map(|(position, away, command)| Happens::LostSupply { position, away, command }),
    ]
}

/// More periods than a ring whose devices are all there takes to be set up again.
const SET_UP_WITHIN: usize = 3_000;

/// The machine beside its rules.
struct Checked {
    rig: Rig,
    rules: Rules,
    /// Since the last period.
    sent: Vec<(CommandId, Command)>,
}

impl Checked {
    fn command(&mut self, command: Command) {
        let (name, value) = match command {
            Command::Output(output, value) => (OUTPUTS[output], value),
            Command::Ask(block, level) => (ASK[block], Value::Boolean(level)),
            Command::SetLamp => (SET_LAMP, ON),
        };
        self.sent.push((self.rig.send(name, value), command));
    }

    fn happens(&mut self, happens: Happens) -> Result<(), TestCaseError> {
        match happens {
            Happens::Late(periods) => {
                self.rig.stall(periods * MS);
                self.period(periods, Exchange::Whole)?;
            }
            Happens::Periods(periods, exchange) => {
                self.rig.sim.set_failing(exchange == Exchange::NoFrame);
                self.rig.sim.set_silent(EL4002, exchange == Exchange::LightMissing);
                (0..periods).try_for_each(|_| self.period(0, exchange))?;
                self.rig.sim.set_failing(false);
                self.rig.sim.set_silent(EL4002, false);
            }
            Happens::LostSupply { position, away, command } => {
                let set_ups = self.rig.sim.set_ups();
                self.rig.sim.lose_supply(position);
                (0..=away).try_for_each(|_| self.period(0, Exchange::SetUpMissing))?;
                self.rig.sim.return_supply(position);
                self.command(command);
                for _ in 0..SET_UP_WITHIN {
                    self.rig.step();
                    if self.rig.sim.set_ups() > set_ups {
                        return self.is_as_ruled(0, Exchange::WholeAfterASetUp);
                    }
                    self.is_as_ruled(0, Exchange::SetUpMissing)?;
                }
                prop_assert!(false, "the ring is not set up again");
            }
        }
        Ok(())
    }

    fn period(&mut self, late: u32, exchange: Exchange) -> Result<(), TestCaseError> {
        self.rig.step();
        self.is_as_ruled(late, exchange)
    }

    /// The machine after a period is as the rules have it.
    fn is_as_ruled(&mut self, late: u32, exchange: Exchange) -> Result<(), TestCaseError> {
        let (rig, rules) = (&self.rig, &mut self.rules);
        rules.period(late, exchange, &std::mem::take(&mut self.sent));
        let period = rules.period;
        let value = |name: &str| rig.reading(name).value;
        let level = Value::Boolean;

        let why = rules.not_in_control();
        prop_assert_eq!(cause_told(rig), why.map(|cause| in_words(cause)), "the loss told, in period {}", period);
        prop_assert_eq!(value(SEEN), level(why.is_none()), "in control as a block reads it, in period {}", period);
        prop_assert_eq!(&rig.outcomes, &rules.outcomes, "outcomes with their periods, in period {}", period);
        prop_assert_eq!(OUTPUTS.map(value), rules.outputs, "outputs as shown, in period {}", period);
        prop_assert_eq!(ASK.map(value), rules.asks.map(level), "virtual signals, in period {}", period);

        let failed = rig.reading(EXCHANGE_FAILED);
        let expected = (level(rules.exchanged.is_err()), Some(period));
        prop_assert_eq!((failed.value, failed.fresh_at), expected, "exchange failed, in period {}", period);
        let failures = Value::Integer(rules.failed_exchanges);
        prop_assert_eq!(value(FAILED_EXCHANGES), failures, "failed exchanges, in period {}", period);
        prop_assert_eq!(rig.reading("Closed").fresh_at, rules.last_whole, "age of an input, in period {}", period);

        let (lamp, light) = on_the_wire(rules.carried);
        if !matches!(exchange, Exchange::NoFrame | Exchange::SetUpMissing) {
            prop_assert_eq!(rig.sim.outputs(EL2008), lamp, "lamp on the ring, in period {}", period);
        }
        if exchange.result().is_ok() {
            prop_assert_eq!(rig.sim.outputs(EL4002), light, "light and dimmer on the ring, in period {}", period);
        }
        Ok(())
    }
}

/// The cause of the loss of control that the last period tells; `None` for control.
fn cause_told(rig: &Rig) -> Option<String> {
    let machine = &rig.port.description;
    let target = &machine.targets[usize::from(machine.target(CONTROL_LOSS).unwrap())];
    let code = rig.reading(CONTROL_LOSS).value.integer().unwrap();
    target.meaning_of(u32::try_from(code).unwrap()).map(str::to_owned)
}

/// A cause as it is told, which names a block that asked.
fn in_words(cause: NotReached) -> String {
    match cause {
        NotReached::AskedFor(block) => format!("{}: {cause}", ASK[usize::from(block)]),
        cause => cause.to_string(),
    }
}

/// The bytes the two output terminals get for the values of [`OUTPUTS`].
fn on_the_wire(outputs: [Value; 3]) -> (Vec<u8>, Vec<u8>) {
    let [Value::Boolean(lamp), Value::Integer(counts), Value::Float(Some(volts))] = outputs else {
        panic!("a value of another kind: {outputs:?}");
    };
    let words = [(volts * 1000.0) as i16, counts as i16];
    (vec![u8::from(lamp) << 7], words.into_iter().flat_map(i16::to_le_bytes).collect())
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    /// Each time the commands sent before the next period, and what happens then.
    #[test]
    fn whatever_happens_the_machine_is_controlled_as_its_rules_say(
        history in prop::collection::vec((prop::collection::vec(commands(), 0..3), happens()), 1..25)
    ) {
        let rig = Rig::new(machine());
        let mut machine = Checked { rules: Rules::new(&rig), rig, sent: Vec::new() };
        let set_ups = 1 + history.iter().filter(|(_, happens)| matches!(happens, Happens::LostSupply { .. })).count();
        for (commands, happens) in history {
            commands.into_iter().for_each(|command| machine.command(command));
            machine.happens(happens)?;
        }
        // In control from the second period after the blocks stopped asking.
        machine.command(Command::Ask(0, false));
        machine.command(Command::Ask(1, false));
        (0..3).try_for_each(|_| machine.period(0, Exchange::Whole))?;
        prop_assert!(machine.rules.not_in_control().is_none() && machine.rules.waiting.is_empty());
        prop_assert_eq!(machine.rig.sim.set_ups(), set_ups as u64, "set-ups of the ring");
    }
}

// -- what the outputs' terminals do by themselves --

/// Whether the output terminal's outputs are on, as the terminal has them and not as its last
/// frame carried them.
fn is_on(rig: &Rig) -> bool {
    rig.sim.with_device::<SimTerminal, _>(EL2008, |terminal| terminal.outputs() != [0])
}

#[test]
fn an_output_that_its_terminal_let_go_of_by_itself_does_not_come_on_again_when_frames_return() {
    let ways: [(&str, fn(&mut Rig, usize)); 2] = [
        ("no frame comes back", |rig, periods| {
            rig.sim.set_failing(true);
            rig.steps(periods);
            rig.sim.set_failing(false);
        }),
        ("the server is late", |rig, periods| rig.stall(rig.port.description.period * periods as u32)),
    ];
    let let_go_after = OUTPUTS_LET_GO_AFTER.as_millis() as usize;
    for (way, loses) in ways {
        // Around the time the terminal takes, with the longest limit the start takes.
        for periods in let_go_after - 5..let_go_after + 5 {
            let mut config = clamp();
            config.control_lost_after(OUTPUTS_LET_GO_AFTER - MS);
            let mut rig = Rig::new(config);
            rig.steps(2);
            rig.send("Lamp", ON);
            rig.steps(2);
            assert!(is_on(&rig));
            loses(&mut rig, periods);
            let let_go = !is_on(&rig);
            assert_eq!(let_go, periods >= let_go_after, "{way} for {periods} periods");
            for _ in 0..5 {
                rig.step();
                assert!(!(let_go && is_on(&rig)), "{way} for {periods} periods");
            }
        }
    }
}

// -- a ring that is not the machine's --

#[test]
fn on_a_ring_that_is_not_the_machines_the_machine_is_never_in_control() {
    let mut ring = clamp_ring();
    ring[usize::from(EL2008)] = Box::new(SimTerminal::new("EL1008"));
    let mut rig = Rig::start(clamp(), ring, &RealtimeConfig::default()).unwrap();
    rig.steps(3);
    assert!(!rig.in_control());
    let lamp = rig.send("Lamp", ON);
    rig.step();
    let refused = Outcome::Rejected(Reason::DevicesNotReached(NotReached::RingMismatch));
    assert_eq!(rig.outcome(lamp), Some(refused));
}

// -- the limit --

fn accepted(period: Duration, limit: Option<Duration>) -> bool {
    let mut config = Config::new("empty", period);
    if let Some(limit) = limit {
        config.control_lost_after(limit);
    }
    match check(config) {
        Ok(()) => true,
        Err(StartError::Config(_)) => false,
        Err(other) => panic!("{other}"),
    }
}

#[test]
fn a_limit_after_which_output_terminals_let_go_by_themselves_stops_the_start() {
    assert!(accepted(MS, Some(OUTPUTS_LET_GO_AFTER - MS)));
    assert!(!accepted(MS, Some(OUTPUTS_LET_GO_AFTER)));
}

#[test]
fn a_limit_that_a_single_failed_exchange_takes_stops_the_start() {
    // From one whole exchange to the check after a failed one two periods pass.
    let period = 40 * MS;
    assert!(!accepted(period, Some(2 * period)));
    assert!(accepted(period, Some(2 * period + MS)));
    // However short the period, a failed exchange waits for its frame.
    assert!(!accepted(MS, Some(3 * MS)));
}

#[test]
fn without_a_stated_limit_a_machine_starts_at_its_usual_periods_and_not_at_one_too_long_for_any_limit() {
    for usual in [MS, 10 * MS] {
        assert!(accepted(usual, None), "{usual:?}");
    }
    let long = OUTPUTS_LET_GO_AFTER / 2;
    assert!(!accepted(long, None) && !accepted(long, Some(OUTPUTS_LET_GO_AFTER - MS)));
}
