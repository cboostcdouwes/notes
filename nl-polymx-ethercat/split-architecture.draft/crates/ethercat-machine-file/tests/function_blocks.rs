//! Function blocks named in a machine file: the types a file may use, and the `fallback` type
//! through the cycle on the clamp's simulated ring.

mod common;

use common::{CLAMP, Rig, clamp_ring, families};
use ethercat_machine_file::{FunctionBlockTypes, LoadError, Machine};
use ethercat_port::{Outcome, Reason, Value};
use ethercat_realtime::{Config, OUTPUTS_LET_GO_AFTER, RealtimeConfig, StartError};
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

/// Whether the start refuses the configuration before it touches the bus.
fn refused_at_the_start(config: Config) -> bool {
    matches!(Rig::start(config, clamp_ring(), &RealtimeConfig::default()), Err(StartError::Config(_)))
}

fn refused(text: &str) -> bool {
    refused_at_the_start(config_with(text, &FunctionBlockTypes::every_machines()))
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

#[derive(Deserialize)]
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

#[test]
fn a_type_no_list_has_stops_the_start() {
    let latch = "[function.LampLatch]\ntype = \"latch\"\noutput = \"Lamp\"\n";
    assert!(refused(&clamp_with(latch)));
    let none = FunctionBlockTypes::new();
    assert!(refused_at_the_start(config_with(&clamp_with(VALVES), &none)));
}

#[test]
fn a_key_its_type_does_not_have_stops_the_start() {
    assert!(refused(&clamp_with(&format!("{VALVES}sticky = true\n"))));
}

#[test]
fn a_signal_a_block_names_that_the_machine_lacks_stops_the_start() {
    assert!(refused(&clamp_with(&VALVES.replace("\"Open\"", "\"Opne\""))));
}

#[test]
fn a_function_table_without_a_type_is_a_problem_of_the_file() {
    let untyped = VALVES.replace("type = \"mutually_exclusive\"\n", "");
    let LoadError(problems) = Machine::parse(&clamp_with(&untyped)).unwrap_err();
    assert_eq!(problems.len(), 1, "{problems:?}");
}

// -- the fallback type --

const SUPERVISION: &str = "Supervision";
const HEARTBEAT: &str = "Supervision.heartbeat";
const ALIVE: &str = "Supervision.alive";
/// The clamp's period is one millisecond, so this is the block's `quiet_ms` too.
const QUIET_PERIODS: usize = 5;
/// What the light falls back to, in counts.
const DIMMED: i64 = 1000;

fn fallback(keys: &str) -> String {
    clamp_with(&format!("[function.{SUPERVISION}]\ntype = \"fallback\"\nquiet_ms = {QUIET_PERIODS}\n{keys}\n"))
}

/// The clamp with a fallback for its close valve and its light, and its lamp held.
fn supervised() -> Rig {
    started(&fallback(&format!("set = {{ Close = false, Light = {DIMMED} }}\nhold = [\"Lamp\"]")))
}

/// Steps until the clients count as quiet.
fn go_quiet(rig: &mut Rig) {
    rig.steps(QUIET_PERIODS);
    assert_eq!(rig.reading(ALIVE).value, OFF);
}

/// A client's sign of life: the heartbeat at the other level.
fn beat(rig: &mut Rig) -> u64 {
    let level = rig.reading(HEARTBEAT).value == OFF;
    rig.send(HEARTBEAT, Value::Boolean(level))
}

/// Everything on while the clients are alive, then quiet.
fn quiet_after_everything_was_on() -> Rig {
    let mut rig = supervised();
    rig.step();
    for (output, value) in [("Close", ON), ("Lamp", ON), ("Light", Value::Integer(5 * DIMMED))] {
        rig.send(output, value);
    }
    rig.steps(2);
    assert_eq!(rig.reading("Close").value, ON);
    go_quiet(&mut rig);
    rig
}

#[test]
fn the_clients_are_alive_until_the_heartbeat_kept_one_level_for_the_quiet_time() {
    let mut rig = supervised();
    rig.steps(QUIET_PERIODS - 1);
    assert_eq!(rig.reading(ALIVE).value, ON);
    beat(&mut rig);
    rig.steps(QUIET_PERIODS - 1);
    assert_eq!(rig.reading(ALIVE).value, ON, "the toggle started the time anew");
    rig.steps(2);
    assert_eq!(rig.reading(ALIVE).value, OFF);
}

#[test]
fn a_quiet_time_below_two_periods_counts_as_two() {
    let mut rig = started(&fallback("").replace(&format!("quiet_ms = {QUIET_PERIODS}"), "quiet_ms = 0"));
    rig.step();
    assert_eq!(rig.reading(ALIVE).value, ON);
    rig.step();
    assert_eq!(rig.reading(ALIVE).value, OFF);
}

#[test]
fn while_the_clients_are_quiet_each_output_has_its_fallback_and_a_held_one_keeps_its_value() {
    let rig = quiet_after_everything_was_on();
    assert_eq!(rig.reading("Close").value, OFF);
    assert_eq!(rig.reading("Light").value, Value::Integer(DIMMED));
    assert_eq!(rig.reading("Lamp").value, ON);
}

#[test]
fn a_clients_command_to_a_listed_output_is_refused_while_the_clients_are_quiet() {
    let mut rig = quiet_after_everything_was_on();
    for (output, value) in [("Close", ON), ("Lamp", OFF)] {
        let id = rig.send(output, value);
        rig.step();
        assert!(rig.refused_by(id, SUPERVISION), "{output}");
    }
}

#[test]
fn an_output_the_block_does_not_list_is_commanded_while_the_clients_are_quiet() {
    let mut rig = quiet_after_everything_was_on();
    let id = rig.send("Open", ON);
    rig.steps(2);
    assert_eq!(rig.outcome(id), Some(Outcome::Applied));
    assert_eq!(rig.reading("Open").value, ON);
}

#[test]
fn after_a_toggle_commands_are_accepted_again_and_the_outputs_stay_where_they_fell_back_to() {
    let mut rig = quiet_after_everything_was_on();
    beat(&mut rig);
    rig.step();
    assert_eq!(rig.reading(ALIVE).value, ON);
    assert_eq!(rig.reading("Light").value, Value::Integer(DIMMED));
    let id = rig.send("Close", ON);
    rig.steps(2);
    assert_eq!(rig.outcome(id), Some(Outcome::Applied));
}

/// As many periods with a silent ring as lose control of the machine, `each` before every one.
fn lose_control(rig: &mut Rig, each: impl Fn(&mut Rig)) {
    let period = rig.port.description.period;
    rig.sim.set_failing(true);
    for _ in 0..OUTPUTS_LET_GO_AFTER.as_micros() / period.as_micros() {
        each(rig);
        rig.step();
    }
    assert!(!rig.in_control());
    rig.sim.set_failing(false);
}

#[test]
fn a_heartbeat_that_goes_on_through_a_loss_of_control_keeps_the_clients_alive_and_no_fallback_is_set() {
    let mut rig = supervised();
    rig.step();
    lose_control(&mut rig, |rig| {
        beat(rig);
    });
    assert!(!rig.changes(ALIVE).contains(&OFF));
    beat(&mut rig);
    rig.steps(2);
    assert_eq!(rig.reading("Light").value, Value::Integer(0));
    let id = rig.send("Close", ON);
    rig.steps(2);
    assert_eq!(rig.outcome(id), Some(Outcome::Applied));
}

#[test]
fn clients_that_go_quiet_while_control_is_lost_leave_each_output_at_its_fallback_and_a_held_one_off() {
    let mut rig = supervised();
    rig.step();
    rig.send("Lamp", ON);
    rig.steps(2);
    lose_control(&mut rig, |_| ());
    rig.steps(3);
    assert!(rig.in_control());
    assert_eq!(rig.reading(ALIVE).value, OFF);
    assert_eq!(rig.reading("Light").value, Value::Integer(DIMMED));
    assert_eq!(rig.reading("Lamp").value, OFF);
}

#[test]
fn a_command_after_the_toggle_in_one_group_is_accepted() {
    let mut rig = quiet_after_everything_was_on();
    let group = rig.send_group(&[(HEARTBEAT, ON), ("Close", ON)]);
    rig.steps(2);
    assert_eq!(rig.outcome(group[1]), Some(Outcome::Applied));
    assert_eq!(rig.reading("Close").value, ON);
}

#[test]
fn a_heartbeat_written_at_the_level_it_has_does_not_revive() {
    let mut rig = quiet_after_everything_was_on();
    let same = rig.reading(HEARTBEAT).value;
    let group = rig.send_group(&[(HEARTBEAT, same), ("Close", ON)]);
    rig.steps(2);
    assert!(rig.refused_by(group[1], SUPERVISION));
}

#[test]
fn a_fallback_its_output_cannot_take_stops_the_start() {
    for keys in [
        // Of another kind than the output; the light takes integers.
        "set = { Close = 5 }",
        "set = { Close = \"release\" }",
        "set = { Light = true }",
        "set = { Light = 0.5 }",
        "set = { Light = 40.0 }",
        // An input, and a signal the machine lacks.
        "set = { Closed = false }",
        "hold = [\"Closed\"]",
        "set = { Clsoe = false }",
        "hold = [\"Clsoe\"]",
        // Two answers for one output, and no axis.
        "set = { Close = false }\nhold = [\"Close\"]",
        "stop = [\"Close\"]",
    ] {
        assert!(refused(&fallback(keys)), "{keys}");
    }
}

#[test]
fn a_fallback_of_another_kind_than_its_outputs_is_refused_naming_the_block_and_the_output() {
    let config = config_with(&fallback("set = { Light = 40.0 }"), &FunctionBlockTypes::every_machines());
    let Err(StartError::Config(problems)) = Rig::start(config, clamp_ring(), &RealtimeConfig::default()) else {
        panic!("the machine starts");
    };
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains(SUPERVISION) && problems[0].contains("Light"), "{problems:?}");
}

/// The light's table in the clamp's file.
const LIGHT: &str = "[signal.Light]\ndevice = 3\nkind = \"integer\"\nchannel = 1\n";

#[test]
fn an_output_whose_fallback_is_outside_its_limits_keeps_what_it_has() {
    let limits = format!(
        "limits.value = {{ max = {} }}
",
        DIMMED - 1
    );
    let file = fallback(&format!("set = {{ Light = {DIMMED} }}")).replace(LIGHT, &format!("{LIGHT}{limits}"));
    let mut rig = started(&file);
    rig.step();
    let given = rig.send("Light", Value::Integer(DIMMED - 1));
    rig.steps(2);
    assert_eq!(rig.outcome(given), Some(Outcome::Applied));
    rig.steps(2 * QUIET_PERIODS as usize);
    assert_eq!(rig.reading("Light").value, Value::Integer(DIMMED - 1));
}

#[test]
fn a_scaled_output_falls_back_to_a_float_also_where_the_file_writes_it_without_decimals() {
    let in_volts = "scale = { unit = \"V\", device = 3000 }\n";
    for (written, volts) in [("4.5", 4.5), ("4", 4.0)] {
        let file = fallback(&format!("set = {{ Light = {written} }}")).replace(LIGHT, &format!("{LIGHT}{in_volts}"));
        let mut rig = started(&file);
        rig.steps(2 * QUIET_PERIODS as usize);
        assert_eq!(rig.reading("Light").value, Value::Float(Some(volts)), "{written}");
    }
}

#[test]
fn a_rejected_command_names_the_block_as_its_reason() {
    let mut rig = quiet_after_everything_was_on();
    let id = rig.send("Close", ON);
    rig.step();
    let block = rig.function(SUPERVISION);
    assert!(matches!(
        rig.outcome(id),
        Some(Outcome::Rejected(Reason::Refused { function, .. })) if function == block
    ));
}
