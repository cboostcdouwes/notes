//! Function blocks named in a machine file: the types a file may use, and the `fallback` type
//! through the cycle on the clamp's simulated ring.

mod common;

use common::{CLAMP, Rig, families};
use ethercat_machine_file::{FunctionBlockTypes, Machine};
use ethercat_port::{CommandId, Outcome, Value};
use ethercat_realtime::Config;
use proptest::prelude::*;
use rstest::rstest;
use serde::Deserialize;

const ON: Value = Value::Boolean(true);
const OFF: Value = Value::Boolean(false);

/// The clamp's file with these function tables after it.
fn clamp_with(functions: &str) -> String {
    format!("{CLAMP}\n{functions}")
}

/// The devices and signals of a machine file, then its function blocks of `types`.
fn config_with(text: &str, types: &FunctionBlockTypes) -> Config {
    let machine = Machine::parse(text).expect("the file reads");
    let mut config = machine.config(&families());
    machine.function_blocks(&mut config, types);
    config
}

fn started(text: &str) -> Rig {
    Rig::new(config_with(text, &FunctionBlockTypes::every_machines()))
}

// -- the types a file may name --

const VALVES: &str = "[function.Valves]\ntype = \"mutually_exclusive\"\nmembers = [\"Close\", \"Open\"]\n";

#[test]
fn a_block_the_file_names_runs_under_its_name() {
    let mut rig = started(&clamp_with(VALVES));
    rig.step();
    rig.send("Close", ON);
    let second = rig.send("Open", ON);
    rig.steps(2);
    assert!(rig.refused_by(second, "Valves"));
}

#[test]
fn a_guard_the_file_names_makes_its_signal_and_holds_its_targets() {
    let guard = "[function.Keep]\ntype = \"held_guard\"\nrequire = { Close = true }\nrefuse = [\"Close\"]\n";
    let mut rig = started(&clamp_with(guard));
    rig.step();
    rig.send("Close", ON);
    rig.send("Keep", ON);
    let held = rig.send("Close", OFF);
    rig.steps(2);
    assert!(rig.refused_by(held, "Keep"));
}

#[test]
fn the_files_blocks_are_added_in_file_order_after_what_the_configuration_holds() {
    let second = VALVES.replace("Valves", "Second");
    let machine = Machine::parse(&clamp_with(&format!("{VALVES}{second}"))).unwrap();
    let mut config = machine.config(&families());
    config.on_cycle("WrittenInCode", |_| ());
    machine.function_blocks(&mut config, &FunctionBlockTypes::every_machines());
    let rig = Rig::new(config);
    let names: Vec<&str> = rig.port.description.functions.iter().map(|block| block.name.as_str()).collect();
    assert_eq!(names, ["WrittenInCode", "Valves", "Second"]);
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct LatchKeys {
    output: String,
}

/// A type a machine brings itself: once its output was on, it is set on in every period.
fn with_a_machines_own_type() -> FunctionBlockTypes {
    FunctionBlockTypes::every_machines().block_type("latch", |config, name, keys: LatchKeys| {
        let output = config.output(&keys.output);
        let mut latched = false;
        config.on_cycle(name, move |io| {
            latched |= io.read(output);
            if latched {
                io.set(output, true);
            }
        });
    })
}

#[test]
fn a_file_names_a_type_the_machine_added_to_the_list() {
    let latch = "[function.LampLatch]\ntype = \"latch\"\noutput = \"Lamp\"\n";
    let mut rig = Rig::new(config_with(&clamp_with(latch), &with_a_machines_own_type()));
    rig.step();
    rig.send("Lamp", ON);
    rig.step();
    rig.send("Lamp", OFF);
    rig.steps(2);
    assert_eq!(rig.reading("Lamp").value, ON);
}

// -- the fallback type --

const SUPERVISION: &str = "Supervision";
const HEARTBEAT: &str = "Supervision.heartbeat";
const ALIVE: &str = "Supervision.alive";
/// What the light falls back to, in counts.
const DIMMED: i64 = 1000;

/// The outputs, each with what it falls back to. The block holds the lamp and does not list the
/// other valve.
const OUTPUTS: [(&str, Option<Value>); 4] =
    [("Close", Some(OFF)), ("Light", Some(Value::Integer(DIMMED))), ("Lamp", None), ("Open", None)];
const NOT_LISTED: usize = 3;
const AT_THE_START: [Value; 4] = [OFF, Value::Integer(0), OFF, OFF];

/// The clamp's period is a millisecond, so the block's `quiet_ms` counts periods.
fn supervised(quiet_ms: usize) -> Rig {
    started(&clamp_with(&format!(
        "[function.{SUPERVISION}]\ntype = \"fallback\"\nquiet_ms = {quiet_ms}\n\
         set = {{ Close = false, Light = {DIMMED} }}\nhold = [\"Lamp\"]\n"
    )))
}

#[derive(Debug, Clone, Copy)]
enum Sent {
    /// The heartbeat at this level, which is a sign of life where it had the other one.
    Heartbeat(bool),
    /// To the output of this place in [`OUTPUTS`].
    Output(usize, Value),
}

/// The rules of the block.
struct Fallback {
    /// For so many periods the heartbeat may keep one level.
    quiet: usize,
    heartbeat: bool,
    /// The heartbeat at the end of the last period, and for how many periods it had that level.
    kept: (bool, usize),
    alive: bool,
    outputs: [Value; 4],
}

impl Fallback {
    /// Gives whether the block accepts the command.
    fn accepts(&mut self, sent: Sent) -> bool {
        match sent {
            Sent::Heartbeat(level) => {
                self.alive |= level != self.heartbeat;
                self.heartbeat = level;
            }
            Sent::Output(output, _) if !self.alive && output != NOT_LISTED => return false,
            Sent::Output(output, value) => self.outputs[output] = value,
        }
        true
    }

    fn period_ends(&mut self) {
        let (level, periods) = self.kept;
        self.kept = (self.heartbeat, if self.heartbeat == level { periods + 1 } else { 0 });
        self.alive = self.kept.1 < self.quiet;
        if !self.alive {
            for (output, (_, fallback)) in self.outputs.iter_mut().zip(OUTPUTS) {
                *output = fallback.unwrap_or(*output);
            }
        }
    }
}

#[derive(Debug, Clone)]
enum Happens {
    /// A period with these commands.
    Period(Vec<Sent>),
    /// The ring is silent until control of the machine is lost, and then whole again.
    ControlLost { heartbeat_goes_on: bool },
}

fn sent() -> impl Strategy<Value = Sent> {
    prop_oneof![
        any::<bool>().prop_map(Sent::Heartbeat),
        (0..5000i64).prop_map(|counts| Sent::Output(1, Value::Integer(counts))),
        (prop::sample::select(vec![0, 2, 3]), any::<bool>())
            .prop_map(|(output, level)| Sent::Output(output, Value::Boolean(level))),
    ]
}

fn happens() -> impl Strategy<Value = Happens> {
    prop_oneof![
        10 => Just(Happens::Period(Vec::new())),
        10 => prop::collection::vec(sent(), 1..4).prop_map(Happens::Period),
        1 => any::<bool>().prop_map(|heartbeat_goes_on| Happens::ControlLost { heartbeat_goes_on }),
    ]
}

/// The block beside its rules.
struct Supervised {
    rig: Rig,
    rules: Fallback,
    accepted: Vec<CommandId>,
}

impl Supervised {
    fn period(&mut self, commands: Vec<Sent>) -> Result<(), TestCaseError> {
        let had_control = self.rig.state.is_some() && self.rig.in_control();
        let ids: Vec<_> = commands
            .iter()
            .map(|sent| match sent {
                Sent::Heartbeat(level) => self.rig.send(HEARTBEAT, Value::Boolean(*level)),
                Sent::Output(output, value) => self.rig.send(OUTPUTS[*output].0, *value),
            })
            .collect();
        self.rig.step();
        if had_control && !self.rig.in_control() {
            self.rules.outputs = AT_THE_START;
        }
        for (sent, id) in commands.into_iter().zip(ids) {
            match self.rules.accepts(sent) {
                true => self.accepted.push(id),
                false => prop_assert!(self.rig.refused_by(id, SUPERVISION), "{:?}: {:?}", sent, self.rig.outcome(id)),
            }
        }
        self.rules.period_ends();
        prop_assert_eq!(self.rig.reading(ALIVE).value, Value::Boolean(self.rules.alive), "the clients are alive");
        prop_assert_eq!(OUTPUTS.map(|(name, _)| self.rig.reading(name).value), self.rules.outputs);
        Ok(())
    }

    fn happens(&mut self, happens: Happens) -> Result<(), TestCaseError> {
        let heartbeat_goes_on = match happens {
            Happens::Period(commands) => return self.period(commands),
            Happens::ControlLost { heartbeat_goes_on } => heartbeat_goes_on,
        };
        // An exchange carries what was accepted.
        self.period(Vec::new())?;
        self.rig.sim.set_failing(true);
        while self.rig.in_control() {
            let beat = heartbeat_goes_on.then_some(Sent::Heartbeat(!self.rules.heartbeat));
            self.period(beat.into_iter().collect())?;
        }
        self.rig.sim.set_failing(false);
        (0..2).try_for_each(|_| self.period(Vec::new()))?;
        prop_assert!(self.rig.in_control());
        Ok(())
    }
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn while_the_heartbeat_keeps_one_level_too_long_listed_outputs_fall_back_or_are_held_and_refuse_clients(
        quiet_ms in 0..7usize,
        history in prop::collection::vec(happens(), 1..60),
    ) {
        let rules = Fallback {
            quiet: quiet_ms.max(2),
            heartbeat: false,
            kept: (false, 0),
            alive: true,
            outputs: AT_THE_START,
        };
        let mut supervised = Supervised { rig: supervised(quiet_ms), rules, accepted: Vec::new() };
        (0..2).try_for_each(|_| supervised.period(Vec::new()))?;
        for happens in history {
            supervised.happens(happens)?;
        }
        supervised.period(Vec::new())?;
        for id in &supervised.accepted {
            prop_assert_eq!(supervised.rig.outcome(*id), Some(Outcome::Applied));
        }
    }
}

/// What the light has once the clients are quiet, after a client gave it a value.
#[rstest]
#[case::within_its_limits("limits.value = { max = 1000 }", "1000", Value::Integer(500), Value::Integer(1000))]
#[case::outside_its_limits("limits.value = { max = 999 }", "1000", Value::Integer(999), Value::Integer(999))]
#[case::in_its_unit("scale = { unit = \"V\", device = 3000 }", "4.5", Value::Float(Some(7.0)), Value::Float(Some(4.5)))]
#[case::in_its_unit_without_decimals(
    "scale = { unit = \"V\", device = 3000 }",
    "4",
    Value::Float(Some(7.0)),
    Value::Float(Some(4.0))
)]
fn an_output_falls_back_to_a_value_in_its_unit_and_keeps_what_it_has_where_its_limits_refuse_that(
    #[case] light: &str,
    #[case] set: &str,
    #[case] given: Value,
    #[case] falls_back_to: Value,
) {
    const QUIET_PERIODS: usize = 5;
    let table = "[signal.Light]\n";
    assert!(CLAMP.contains(table));
    let block = format!(
        "[function.{SUPERVISION}]\ntype = \"fallback\"\nquiet_ms = {QUIET_PERIODS}\nset = {{ Light = {set} }}\n"
    );
    let mut rig = started(&clamp_with(&block).replace(table, &format!("{table}{light}\n")));
    rig.step();
    let given = rig.send("Light", given);
    rig.steps(2);
    assert_eq!(rig.outcome(given), Some(Outcome::Applied));
    rig.steps(QUIET_PERIODS);
    assert_eq!(rig.reading("Light").value, falls_back_to);
}
