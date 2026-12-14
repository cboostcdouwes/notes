mod common;

use common::{CLAMP, EL2008, EL4002, Rig, parts, terminals};
use ethercat_devices_beckhoff::SimTerminal;
use ethercat_port::{Outcome, Reason, Value};
use ethercat_realtime::*;
use serde::Deserialize;
use std::sync::atomic::{AtomicU64, Ordering};

const ON: Value = Value::Digital(true);
const OFF: Value = Value::Digital(false);

fn rejected_by(rig: &Rig, id: u64, rule: &str) -> bool {
    matches!(rig.outcome(id), Some(Outcome::Rejected(Reason::Rule { rule: r, .. })) if r == rig.rule(rule))
}

// -- machine file --

/// The problems a machine file has once its devices are bound; the bus is never reached.
fn binding_problems(text: &str) -> Vec<String> {
    let machine = Machine::parse(text).unwrap();
    let (bus, _sim) = SimBus::with_ring(terminals(&machine), machine.period);
    match build(machine, bus, &parts(), &RealtimeConfig::default()) {
        Err(StartError::Config(problems)) => problems,
        _ => panic!("expected a configuration error"),
    }
}

#[test]
fn a_machine_file_reports_every_problem_the_loader_can_see_at_once() {
    let text = CLAMP
        .replace(
            "[signal.Opened]\ndevice = 1\nchannel = 1",
            "[signal.Opened]\ndevice = 9\nchannel = 1",
        )
        .replace("[rule.KeepClosed]", "[rule.Lamp]");
    let LoadError(problems) = Machine::parse(&text).unwrap_err();
    let mentions = |needle: &str| problems.iter().any(|p| p.contains(needle));
    assert!(mentions("Opened"), "{problems:?}");
    assert!(mentions("name Lamp"), "{problems:?}");
    assert_eq!(problems.len(), 2, "{problems:?}");
}

#[test]
fn a_machine_file_reports_every_problem_the_devices_see_at_once() {
    let text = CLAMP
        .replace(
            "[signal.Lamp]\ndevice = 2\nchannel = 7",
            "[signal.Lamp]\ndevice = 2\nchannel = 8",
        )
        .replace("[signal.Light]\ndevice = 3", "[signal.Light]\ndevice = 2")
        .replace(
            "[signal.Closed]\ndevice = 1\nchannel = 0",
            "[signal.Closed]\ndevice = 0\nchannel = 0",
        );
    let problems = binding_problems(&text);
    let mentions = |needle: &str| problems.iter().any(|p| p.contains(needle));
    assert!(mentions("Lamp: channel 8"), "{problems:?}");
    assert!(mentions("Light"), "{problems:?}");
    assert!(mentions("Closed"), "{problems:?}");
}

#[test]
fn an_unknown_field_in_the_machine_file_is_refused() {
    let text = CLAMP.replace("[signal.Lamp]\n", "[signal.Lamp]\nfallback = false\n");
    assert!(binding_problems(&text).iter().any(|p| p.contains("Lamp")));
    let text = CLAMP.replace("period_us = 1000", "period_us = 1000\nfallback = false");
    assert!(Machine::parse(&text).is_err());
}

#[test]
fn rules_that_dont_bind_are_all_reported_at_start() {
    let text = format!(
        "{CLAMP}\n[rule.Bad1]\nkind = \"mutually_exclusive\"\nmembers = [\"Close\", \"Nope\"]\n\n[rule.Bad2]\nkind = \"no_such_kind\"\n\n[rule.Bad3]\nkind = \"mutually_exclusive\"\nmembers = [\"Close\", \"Closed\"]\n"
    );
    let machine = Machine::parse(&text).unwrap();
    let (bus, _sim) = SimBus::with_ring(terminals(&machine), machine.period);
    let Err(StartError::Config(problems)) =
        build(machine, bus, &parts(), &RealtimeConfig::default())
    else {
        panic!("expected a configuration error")
    };
    assert_eq!(problems.len(), 3, "{problems:?}");
    assert!(problems[0].contains("Bad1") && problems[0].contains("Nope"));
    assert!(problems[1].contains("Bad2") && problems[1].contains("no_such_kind"));
    assert!(problems[2].contains("Bad3") && problems[2].contains("digital_in"));
}

// -- exchange and outcomes --

#[test]
fn a_command_is_applied_once_the_exchange_carrying_it_is_acknowledged() {
    let mut rig = Rig::new(CLAMP, &parts());
    rig.step();
    let id = rig.send("Lamp", ON);
    rig.step();
    assert_eq!(rig.outcome(id), None, "encoded, not yet exchanged");
    assert_eq!(rig.sim.outputs(EL2008), [0]);
    rig.step();
    assert_eq!(rig.outcome(id), Some(Outcome::Applied));
    assert_eq!(
        rig.outcomes[&id].1, 3,
        "the period whose exchange carried it"
    );
    assert_eq!(rig.sim.outputs(EL2008), [0b1000_0000]);
}

#[test]
fn analog_outputs_reach_the_terminal_and_out_of_range_counts_are_refused() {
    let mut rig = Rig::new(CLAMP, &parts());
    rig.step();
    let ok = rig.send("Light", Value::Analog(16384));
    let low = rig.send("Light", Value::Analog(-1));
    let digital = rig.send("Light", ON);
    rig.steps(2);
    assert_eq!(rig.outcome(ok), Some(Outcome::Applied));
    assert_eq!(
        rig.outcome(low),
        Some(Outcome::Rejected(Reason::OutOfRange))
    );
    assert_eq!(
        rig.outcome(digital),
        Some(Outcome::Rejected(Reason::WrongValueKind))
    );
    assert_eq!(rig.sim.outputs(EL4002), [0, 0, 0x00, 0x40]);
}

#[test]
fn inputs_are_decoded_with_their_polarity() {
    let mut rig = Rig::new(CLAMP, &parts());
    rig.set_input(1, 0, true);
    rig.step();
    assert_eq!(rig.reading("Closed").value, ON);
    assert_eq!(
        rig.reading("Opened").value,
        ON,
        "active low: a low channel reads true"
    );
    rig.set_input(1, 1, true);
    rig.step();
    assert_eq!(rig.reading("Opened").value, OFF);
}

#[test]
fn an_input_never_exchanged_is_never_fresh() {
    let mut rig = Rig::new(CLAMP, &parts());
    rig.sim.set_failing(true);
    rig.steps(3);
    assert_eq!(rig.reading("Closed").fresh_at, None);
}

#[test]
fn writing_an_input_is_refused() {
    let mut rig = Rig::new(CLAMP, &parts());
    rig.step();
    let id = rig.send("Closed", ON);
    rig.step();
    assert_eq!(rig.outcome(id), Some(Outcome::Rejected(Reason::ReadOnly)));
}

// -- failures --

#[test]
fn after_a_failed_exchange_readings_age_and_commands_are_rejected() {
    let mut rig = Rig::new(CLAMP, &parts());
    rig.steps(2);
    rig.sim.set_failing(true);
    rig.step();
    let id = rig.send("Lamp", ON);
    rig.steps(2);
    assert_eq!(rig.reading("Closed").fresh_at, Some(2));
    assert!(!rig.state.as_ref().unwrap().bus.exchanging);
    assert_eq!(rig.state.as_ref().unwrap().bus.failed_exchanges, 3);
    assert_eq!(
        rig.outcome(id),
        Some(Outcome::Rejected(Reason::NotExchanging))
    );

    rig.sim.set_failing(false);
    rig.step();
    assert_eq!(rig.reading("Closed").fresh_at, Some(6));
    assert_eq!(
        rig.changes("bus.exchange_failed"),
        [ON, OFF]
    );
}

#[test]
fn a_command_waits_for_an_acknowledged_exchange_when_the_next_one_fails() {
    let mut rig = Rig::new(CLAMP, &parts());
    rig.step();
    let id = rig.send("Lamp", ON);
    rig.step();
    rig.sim.set_failing(true);
    rig.steps(3);
    assert_eq!(rig.outcome(id), None, "not carried yet, and not lost");
    rig.sim.set_failing(false);
    rig.step();
    assert_eq!(rig.outcome(id), Some(Outcome::Applied));
}

#[test]
fn a_ring_that_differs_from_the_description_reports_every_difference_and_rejects_every_command() {
    let machine = Machine::parse(CLAMP).unwrap();
    let ring: Vec<Box<dyn SimDevice>> = ["EK1100", "EL2008", "EL1008", "EL4002", "EL1084"]
    .into_iter()
    .map(|model| Box::new(SimTerminal::new(model)) as Box<dyn SimDevice>)
    .collect();
    let (bus, sim) = SimBus::with_ring(ring, machine.period);
    let Started { cycle, port, .. } =
        build(machine, bus, &parts(), &RealtimeConfig::default()).unwrap();
    let mismatches = port.description.ring_mismatches.clone();
    let mut rig = Rig::from_parts(cycle, port, sim);

    assert_eq!(mismatches.len(), 3, "{mismatches:?}");
    assert!(mismatches[0].starts_with("position 1"));
    assert!(mismatches[1].starts_with("position 2"));
    assert!(mismatches[2].contains("EL1084") && mismatches[2].contains("nothing declares"));

    rig.step();
    let lamp = rig.send("Lamp", ON);
    let guard = rig.send("KeepClosed", ON);
    rig.steps(2);
    assert_eq!(
        rig.outcome(lamp),
        Some(Outcome::Rejected(Reason::RingMismatch))
    );
    assert_eq!(
        rig.outcome(guard),
        Some(Outcome::Rejected(Reason::RingMismatch))
    );
    assert_eq!(rig.sim.exchanges(), 0, "the ring stays in PRE-OP");
}

#[test]
fn missed_periods_are_counted_in_the_state() {
    let mut rig = Rig::new(CLAMP, &parts());
    rig.cycle.step(3);
    rig.read();
    assert_eq!(rig.state.as_ref().unwrap().bus.overruns, 3);
}

#[test]
fn a_flood_of_commands_is_spread_over_periods_or_refused() {
    let config = RealtimeConfig {
        max_commands_per_period: 4,
        ..RealtimeConfig::default()
    };
    let mut rig = Rig::with_config(CLAMP, &parts(), &config);
    rig.step();
    let target = rig.port.description.target("Lamp").unwrap();
    let mut accepted = Vec::new();
    for id in 0..100 {
        if rig
            .port
            .commands
            .submit(ethercat_port::Command {
                id,
                target,
                value: ON,
            })
            .is_ok()
        {
            accepted.push(id);
        }
    }
    assert_eq!(
        accepted.len(),
        config.capacities.commands,
        "the rest was refused with Full"
    );

    rig.step();
    let after_one = rig.sim.exchanges();
    rig.steps(accepted.len() / 4 + 1);
    assert!(rig.sim.exchanges() > after_one);
    let applied = accepted
        .iter()
        .filter(|id| rig.outcome(**id) == Some(Outcome::Applied))
        .count();
    assert_eq!(applied, accepted.len());
    let first_period = accepted.iter().map(|id| rig.outcomes[id].1).min().unwrap();
    let in_first = accepted
        .iter()
        .filter(|id| rig.outcomes[*id].1 == first_period)
        .count();
    assert_eq!(in_first, 4, "at most four commands per period");
}

// -- protection rules --

static EVALUATIONS: AtomicU64 = AtomicU64::new(0);

struct CountEvaluations;

impl Rule for CountEvaluations {
    fn evaluate(&mut self, _view: &View, _actions: &mut Actions) {
        EVALUATIONS.fetch_add(1, Ordering::Relaxed);
    }
}

impl RuleKind for CountEvaluations {
    const KIND: &'static str = "count_evaluations";
    type Config = toml::Table;
    fn bind(_config: toml::Table, _binder: &mut Binder) -> Result<Self, String> {
        Ok(CountEvaluations)
    }
}

#[test]
fn the_rules_still_run_in_a_period_whose_exchange_failed() {
    let text = format!("{CLAMP}\n[rule.Counter]\nkind = \"count_evaluations\"\n");
    let mut rig = Rig::new(&text, &parts().rule::<CountEvaluations>());
    rig.sim.set_failing(true);
    rig.steps(5);
    assert_eq!(EVALUATIONS.load(Ordering::Relaxed), 5);
}

/// Keeps an output off while an input reads true.
struct OffWhile {
    output: Output,
    input: Input,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OffWhileConfig {
    output: String,
    input: String,
}

impl RuleKind for OffWhile {
    const KIND: &'static str = "off_while";
    type Config = OffWhileConfig;
    fn bind(config: OffWhileConfig, binder: &mut Binder) -> Result<Self, String> {
        Ok(OffWhile {
            output: binder.output(&config.output)?,
            input: binder.input(&config.input)?,
        })
    }
}

impl Rule for OffWhile {
    fn evaluate(&mut self, view: &View, actions: &mut Actions) {
        if view.input(self.input) == Some(true) {
            actions.force(self.output, false);
        }
    }
}

fn lamp_off_while_closed() -> (String, Parts) {
    let text = format!(
        "{CLAMP}\n[rule.LampOff]\nkind = \"off_while\"\noutput = \"Lamp\"\ninput = \"Closed\"\n"
    );
    (text, parts().rule::<OffWhile>())
}

#[test]
fn a_rule_overrides_a_command_applied_in_the_same_period() {
    let (text, kinds) = lamp_off_while_closed();
    let mut rig = Rig::new(&text, &kinds);
    rig.sim.record();
    rig.step();
    rig.set_input(1, 0, true);
    let id = rig.send("Lamp", ON);
    rig.steps(3);

    assert!(rejected_by(&rig, id, "LampOff"), "{:?}", rig.outcome(id));
    assert_eq!(rig.reading("Lamp").forced_by, Some(rig.rule("LampOff")));
    assert_eq!(rig.reading("Lamp").value, OFF);
    assert!(
        rig.sim
            .recorded()
            .iter()
            .all(|image| image[usize::from(EL2008)] == [0]),
        "the lamp never went out on"
    );
}

#[test]
fn a_forced_output_refuses_commands_and_keeps_the_forced_value_after_the_rule_lets_go() {
    let (text, kinds) = lamp_off_while_closed();
    let mut rig = Rig::new(&text, &kinds);
    rig.step();
    rig.set_input(1, 0, true);
    rig.steps(2);
    let refused = rig.send("Lamp", ON);
    rig.step();
    assert!(rejected_by(&rig, refused, "LampOff"));

    rig.set_input(1, 0, false);
    rig.steps(3);
    assert_eq!(rig.reading("Lamp").forced_by, None);
    assert_eq!(
        rig.sim.outputs(EL2008),
        [0],
        "the refused command never takes effect"
    );
}

#[test]
fn an_interlock_never_lets_both_members_on_and_allows_switching_in_one_period() {
    let mut rig = Rig::new(CLAMP, &parts());
    rig.sim.record();
    rig.step();
    rig.send("Close", ON);
    rig.step();
    let both = rig.send("Open", ON);
    rig.step();
    assert!(rejected_by(&rig, both, "ClampValves"));

    let off = rig.send("Close", OFF);
    let on = rig.send("Open", ON);
    rig.steps(2);
    assert_eq!(rig.outcome(off), Some(Outcome::Applied));
    assert_eq!(rig.outcome(on), Some(Outcome::Applied));
    let both_on = |image: &Vec<Vec<u8>>| image[usize::from(EL2008)][0] & 0b11 == 0b11;
    assert!(!rig.sim.recorded().iter().any(both_on));
    assert_eq!(rig.sim.outputs(EL2008), [0b10]);
}

// -- change events and conditions --

#[test]
fn a_level_that_changes_is_reported_once_with_the_period_it_changed_in() {
    let mut rig = Rig::new(CLAMP, &parts());
    rig.steps(2);
    rig.set_input(1, 0, true);
    rig.steps(3);
    assert_eq!(rig.changes("Closed"), [ON]);
    assert_eq!(rig.change_periods("Closed"), [3]);
}

/// States a condition of its own while an input reads true.
struct Watch {
    input: Input,
    seen: Local,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WatchConfig {
    input: String,
}

impl RuleKind for Watch {
    const KIND: &'static str = "watch";
    type Config = WatchConfig;
    fn bind(config: WatchConfig, binder: &mut Binder) -> Result<Self, String> {
        Ok(Watch {
            input: binder.input(&config.input)?,
            seen: binder.condition("seen"),
        })
    }
}

impl Rule for Watch {
    fn evaluate(&mut self, view: &View, actions: &mut Actions) {
        if view.input(self.input) == Some(true) {
            actions.raise(self.seen);
        } else {
            actions.clear(self.seen);
        }
    }
}

#[test]
fn a_rule_states_a_condition_that_reads_as_a_target_and_is_reported_when_it_changes() {
    let text = format!("{CLAMP}\n[rule.Watch]\nkind = \"watch\"\ninput = \"Closed\"\n");
    let mut rig = Rig::new(&text, &parts().rule::<Watch>());
    rig.steps(2);
    rig.set_input(1, 0, true);
    rig.steps(2);
    assert_eq!(rig.reading("Watch.seen").value, ON);
    rig.set_input(1, 0, false);
    rig.steps(2);
    assert_eq!(rig.changes("Watch.seen"), [ON, OFF]);
}

/// Keeps an output off while a condition some other part declared lasts.
struct OffWhen {
    output: Output,
    flag: Flag,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OffWhenConfig {
    output: String,
    flag: String,
}

impl RuleKind for OffWhen {
    const KIND: &'static str = "off_when";
    type Config = OffWhenConfig;
    fn bind(config: OffWhenConfig, binder: &mut Binder) -> Result<Self, String> {
        Ok(OffWhen {
            output: binder.output(&config.output)?,
            flag: binder.flag(&config.flag)?,
        })
    }
}

impl Rule for OffWhen {
    fn evaluate(&mut self, view: &View, actions: &mut Actions) {
        if view.raised(self.flag) {
            actions.force(self.output, false);
        }
    }
}

#[test]
fn a_rule_acts_on_a_condition_another_part_declared() {
    let text = format!(
        "{CLAMP}\n[rule.LampOff]\nkind = \"off_when\"\noutput = \"Lamp\"\nflag = \"bus.exchange_failed\"\n"
    );
    let mut rig = Rig::new(&text, &parts().rule::<OffWhen>());
    rig.step();
    rig.send("Lamp", ON);
    rig.steps(2);
    assert_eq!(rig.reading("Lamp").value, ON);

    rig.sim.set_failing(true);
    rig.steps(2);
    assert_eq!(rig.reading("Lamp").value, OFF);
    assert_eq!(rig.reading("Lamp").forced_by, Some(rig.rule("LampOff")));
}

#[test]
fn a_condition_stays_fresh_while_the_exchange_fails() {
    let mut rig = Rig::new(CLAMP, &parts());
    rig.steps(2);
    rig.sim.set_failing(true);
    rig.steps(3);
    let failed = rig.reading("bus.exchange_failed");
    assert_eq!((failed.value, failed.fresh_at), (ON, Some(5)));
    assert_eq!(rig.reading("Closed").fresh_at, Some(2));
}

#[test]
fn writing_a_condition_is_refused() {
    let mut rig = Rig::new(CLAMP, &parts());
    rig.step();
    let id = rig.send("bus.exchange_failed", ON);
    rig.step();
    assert_eq!(rig.outcome(id), Some(Outcome::Rejected(Reason::ReadOnly)));
}

#[test]
fn two_targets_with_one_name_stop_the_start() {
    let text = format!("{CLAMP}\n[signal.\"bus.exchange_failed\"]\ndevice = 1\nchannel = 3\n");
    let problems = binding_problems(&text);
    assert!(
        problems.iter().any(|p| p.contains("bus.exchange_failed")),
        "{problems:?}"
    );
}

/// An EL1008 by its identity whose process image has another size.
struct Oversized(SimTerminal);

impl SimDevice for Oversized {
    fn identity(&self) -> Identity {
        self.0.identity()
    }
    fn image_sizes(&self) -> (usize, usize) {
        (2, 0)
    }
    fn sdo_read(&mut self, index: u16, sub: u8) -> Result<Vec<u8>, u32> {
        self.0.sdo_read(index, sub)
    }
    fn exchange(&mut self, _outputs: &[u8], _inputs: &mut [u8], _period: std::time::Duration) {}
}

#[test]
fn a_device_that_cant_work_with_the_image_the_ring_grants_stops_the_start_naming_it() {
    let machine = Machine::parse(CLAMP).unwrap();
    let mut ring = terminals(&machine);
    ring[1] = Box::new(Oversized(SimTerminal::new("EL1008")));
    let (bus, _sim) = SimBus::with_ring(ring, machine.period);
    let Err(StartError::Bus(message)) = build(machine, bus, &parts(), &RealtimeConfig::default())
    else {
        panic!("expected the start to fail on the bus")
    };
    assert!(message.contains("position 1"), "{message}");
}

// -- client-held guards --

fn closed_clamp() -> Rig {
    let mut rig = Rig::new(CLAMP, &parts());
    rig.step();
    rig.send("Close", ON);
    rig.set_input(1, 0, true);
    rig.steps(2);
    rig
}

#[test]
fn a_held_guard_whose_condition_is_met_refuses_commands_naming_the_guard() {
    let mut rig = closed_clamp();
    let apply = rig.send("KeepClosed", ON);
    rig.step();
    assert_eq!(rig.outcome(apply), Some(Outcome::Applied));
    assert_eq!(rig.reading("KeepClosed").value, ON);

    let open = rig.send("Close", OFF);
    rig.step();
    assert!(rejected_by(&rig, open, "KeepClosed"));
}

#[test]
fn a_held_guard_whose_condition_is_not_met_stays_inactive() {
    let mut rig = Rig::new(CLAMP, &parts());
    rig.step();
    let apply = rig.send("KeepClosed", ON);
    rig.step();
    assert!(rejected_by(&rig, apply, "KeepClosed"));
    assert_eq!(rig.reading("KeepClosed").value, OFF);
    let lamp = rig.send("Close", ON);
    rig.steps(2);
    assert_eq!(rig.outcome(lamp), Some(Outcome::Applied));
}

#[test]
fn a_held_guard_applied_after_a_command_that_breaks_its_condition_is_rejected() {
    let mut rig = closed_clamp();
    let release = rig.send("Close", OFF);
    let apply = rig.send("KeepClosed", ON);
    rig.steps(2);
    assert_eq!(rig.outcome(release), Some(Outcome::Applied));
    assert!(rejected_by(&rig, apply, "KeepClosed"));
}

#[test]
fn applying_an_applied_guard_or_releasing_a_free_one_is_rejected() {
    let mut rig = closed_clamp();
    let release = rig.send("KeepClosed", OFF);
    let first = rig.send("KeepClosed", ON);
    let second = rig.send("KeepClosed", ON);
    rig.step();
    assert!(rejected_by(&rig, release, "KeepClosed"));
    assert_eq!(rig.outcome(first), Some(Outcome::Applied));
    assert!(rejected_by(&rig, second, "KeepClosed"));
}

#[test]
fn releasing_a_refusing_guard_changes_no_output_and_refused_commands_stay_refused() {
    let mut rig = closed_clamp();
    rig.send("KeepClosed", ON);
    rig.step();
    rig.send("Close", OFF);
    rig.send("Open", ON);
    rig.step();
    rig.sim.record();
    let release = rig.send("KeepClosed", OFF);
    rig.steps(3);
    assert_eq!(rig.outcome(release), Some(Outcome::Applied));
    assert!(
        rig.sim
            .recorded()
            .iter()
            .all(|image| image[usize::from(EL2008)] == [0b01])
    );
}

// -- determinism --

fn scenario() -> Vec<Vec<Vec<u8>>> {
    let mut rig = Rig::new(CLAMP, &parts());
    rig.sim.record();
    rig.step();
    rig.send("Close", ON);
    rig.send("Light", Value::Analog(1234));
    rig.steps(3);
    rig.set_input(1, 0, true);
    rig.send("KeepClosed", ON);
    rig.send("Lamp", ON);
    rig.steps(3);
    rig.sim.recorded()
}

#[test]
fn two_runs_of_one_scenario_produce_the_same_output_images() {
    let first = scenario();
    assert!(!first.is_empty());
    assert_eq!(first, scenario());
}
