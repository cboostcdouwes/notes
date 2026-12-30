//! A device that lost its supply comes back without its address and its set-up: the server sets
//! the ring up again by itself, when that is what is missing and only then, while the cycle and
//! its clients go on.

mod common;

use common::{EL2008, EL4002, Rig, clamp, clamp_ring};
use ethercat_devices_beckhoff::SimTerminal;
use ethercat_port::bus_target::IN_CONTROL;
use ethercat_port::device_condition::NOT_ANSWERING;
use ethercat_port::{MailboxError, NotReached, Outcome, Reason, SdoReply, Value};
use ethercat_realtime::{Config, OUTPUTS_LET_GO_AFTER, SetUpStep, WakeUp};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::Receiver;
use std::time::Duration;

const ON: Value = Value::Digital(true);
const OFF: Value = Value::Digital(false);
/// Why a command to a device is refused while one is missing.
const MISSING: Reason = Reason::DevicesNotReached(NotReached::DevicesMissing);
/// Longer than an output terminal keeps its outputs without a frame, and than any limit for the
/// loss of control, in the clamp's periods of a millisecond.
const LOST: usize = OUTPUTS_LET_GO_AFTER.as_millis() as usize + 1;
/// More periods than the server takes to have a ring in control again whose devices are all there.
const SET_UP_WITHIN: usize = 3_000;
/// The start's set-up of the ring.
const THE_STARTS: u64 = 1;

fn in_control(rig: &Rig) -> bool {
    rig.reading(IN_CONTROL).value == ON
}

fn started(config: Config) -> Rig {
    let mut rig = Rig::new(config);
    rig.steps(2);
    assert!(in_control(&rig));
    rig
}

/// Started with the lamp and the light on, which are on two terminals.
fn lit() -> Rig {
    let mut rig = started(clamp());
    applied(&mut rig, "Lamp", ON);
    applied(&mut rig, "Light", Value::Number(1000));
    rig
}

fn applied(rig: &mut Rig, name: &str, value: Value) {
    let id = rig.send(name, value);
    rig.steps(2);
    assert_eq!(rig.outcome(id), Some(Outcome::Applied), "{name}");
}

/// The supply of the terminal at `position` is away for longer than control lasts, and is back
/// afterwards.
fn loses_its_supply(rig: &mut Rig, position: u16) {
    rig.sim.lose_supply(position);
    rig.steps(LOST);
    assert!(!in_control(rig));
    rig.sim.return_supply(position);
}

fn until_in_control(rig: &mut Rig) {
    rig.step_until("the machine is in control again", SET_UP_WITHIN, in_control);
}

/// The devices whose condition of not answering is raised, by ring position.
fn missing(rig: &Rig) -> Vec<u16> {
    let description = &rig.port.description;
    let readings = &rig.state.as_ref().unwrap().readings;
    let raised = description.targets.iter().zip(readings).filter(|(target, reading)| {
        target.not_answering_device().is_some() && reading.value == ON
    });
    raised.map(|(target, _)| target.device.unwrap()).collect()
}

// -- when it runs --

#[test]
fn a_terminal_that_lost_its_supply_is_commanded_as_before_once_it_is_back() {
    let mut rig = lit();
    let lamp = rig.port.description.target("Lamp");
    loses_its_supply(&mut rig, EL2008);
    until_in_control(&mut rig);
    assert_eq!(rig.sim.set_ups(), THE_STARTS + 1);
    // Through the port of before the loss, by the ids of before.
    applied(&mut rig, "Lamp", ON);
    assert_eq!(rig.port.description.target("Lamp"), lamp);
    assert_ne!(rig.sim.outputs(EL2008), [0]);
}

#[test]
fn a_ring_that_becomes_whole_by_itself_is_not_set_up_again() {
    let mut rig = lit();
    let long = 4 * SET_UP_WITHIN;
    let ways: [(&str, &dyn Fn(&mut Rig)); 4] = [
        ("the cable to the ring was out", &|rig| {
            rig.sim.set_failing(true);
            rig.steps(long);
            rig.sim.set_failing(false);
        }),
        ("a cable within the ring was out", &|rig| {
            rig.sim.cut_off_behind(EL2008 - 1, true);
            rig.steps(long);
            rig.sim.cut_off_behind(EL2008 - 1, false);
        }),
        ("the devices came back one after the other", &|rig| {
            rig.sim.cut_off_behind(EL2008 - 1, true);
            rig.steps(LOST);
            rig.sim.set_silent(EL2008, false);
            rig.steps(LOST);
            rig.sim.set_silent(EL4002, false);
        }),
        ("the server was late", &|rig| rig.stall(OUTPUTS_LET_GO_AFTER)),
    ];
    for (way, loses) in ways {
        applied(&mut rig, "Lamp", ON);
        loses(&mut rig);
        rig.step();
        assert_eq!(rig.reading("Lamp").value, OFF, "{way}: control was not lost");
        rig.steps(2);
        assert!(in_control(&rig), "{way}");
        rig.steps(SET_UP_WITHIN);
        assert_eq!(rig.sim.set_ups(), THE_STARTS, "{way}");
    }
}

#[test]
fn a_disturbance_shorter_than_control_lasts_brings_no_set_up() {
    let mut rig = lit();
    rig.sim.set_silent(EL4002, true);
    rig.step();
    rig.sim.set_silent(EL4002, false);
    rig.steps(SET_UP_WITHIN);
    assert_eq!(rig.sim.set_ups(), THE_STARTS);
    assert_ne!(rig.sim.outputs(EL2008), [0]);
}

#[test]
fn while_frames_come_and_go_the_ring_is_not_set_up_again() {
    let mut rig = started(clamp());
    loses_its_supply(&mut rig, EL2008);
    for _ in 0..20 {
        rig.sim.set_failing(true);
        rig.steps(LOST);
        rig.sim.set_failing(false);
        rig.steps(400);
    }
    assert_eq!(rig.sim.set_ups(), THE_STARTS);
    until_in_control(&mut rig);
}

#[test]
fn while_a_device_is_still_missing_there_is_no_set_up_and_the_others_get_what_functions_set() {
    let mut config = clamp();
    let (in_control_is, lamp) = (config.input(IN_CONTROL), config.output("Lamp"));
    config.on_cycle("LampTellsTheLoss", move |io| io.set(lamp, io.read(in_control_is) == Some(false)));
    let mut rig = started(config);
    // Of two that lost their supply one comes back.
    rig.sim.lose_supply(1);
    loses_its_supply(&mut rig, EL4002);
    rig.steps(4 * SET_UP_WITHIN);
    assert_eq!(rig.sim.set_ups(), THE_STARTS);
    assert_ne!(rig.sim.outputs(EL2008), [0]);
    rig.sim.return_supply(1);
    until_in_control(&mut rig);
}

// -- what is left of before --

#[test]
fn after_a_set_up_every_output_is_at_its_start_value_until_its_next_command() {
    let mut rig = lit();
    loses_its_supply(&mut rig, EL2008);
    let refused = rig.send("Lamp", ON);
    until_in_control(&mut rig);
    assert_eq!(rig.outcome(refused), Some(Outcome::Rejected(MISSING)));
    for _ in 0..LOST {
        rig.step();
        // Also the light's, whose terminal kept its supply.
        assert_eq!((rig.sim.outputs(EL2008), rig.sim.outputs(EL4002)), (vec![0], vec![0; 4]));
        assert_eq!((rig.reading("Lamp").value, rig.reading("Light").value), (OFF, Value::Number(0)));
    }
    applied(&mut rig, "Light", Value::Number(7));
    assert_ne!(rig.sim.outputs(EL4002), [0; 4]);
}

#[test]
fn what_a_function_set_while_control_was_lost_is_as_shown_after_the_set_up() {
    let mut config = clamp();
    let (once, always) = (config.output("Lamp"), config.number_output("Light"));
    let set_once = config.virtual_signal("SetOnce", false).client_writable();
    config.on_cycle("Sets", move |io| {
        io.set(always, 7).unwrap();
        if io.read(set_once) {
            io.set(once, true);
            io.set(set_once, false);
        }
    });
    let mut rig = started(config);
    loses_its_supply(&mut rig, EL2008);
    rig.send("SetOnce", ON);
    rig.step();
    assert_eq!(rig.reading("Lamp").value, ON);
    until_in_control(&mut rig);
    rig.step();
    assert_eq!((rig.reading("Lamp").value, rig.sim.outputs(EL2008)), (OFF, vec![0]));
    assert_eq!(rig.reading("Light").value, Value::Number(7));
    assert_ne!(rig.sim.outputs(EL4002), [0; 4]);
}

#[test]
fn what_a_client_wrote_to_a_virtual_signal_lives_through_a_set_up() {
    let mut config = clamp();
    let _note = config.virtual_signal("Note", 0).client_writable();
    let mut rig = started(config);
    applied(&mut rig, "Note", Value::Number(7));
    loses_its_supply(&mut rig, EL2008);
    until_in_control(&mut rig);
    assert_eq!(rig.reading("Note").value, Value::Number(7));
}

#[test]
fn an_input_reads_what_its_terminal_reports_after_the_set_up() {
    let mut rig = started(clamp());
    rig.set_input(1, 0, true);
    rig.step();
    loses_its_supply(&mut rig, 1);
    rig.set_input(1, 0, false);
    until_in_control(&mut rig);
    let closed = rig.reading("Closed");
    assert_eq!(closed.value, OFF);
    assert_eq!(closed.fresh_at, Some(rig.state.as_ref().unwrap().period));
}

// -- a set-up that fails --

#[test]
fn a_set_up_that_fails_is_tried_again_until_it_succeeds_and_the_server_serves_meanwhile() {
    for step in [SetUpStep::Discovery, SetUpStep::ProcessData, SetUpStep::SafeOp, SetUpStep::Op] {
        let mut config = clamp();
        let _note = config.virtual_signal("Note", 0).client_writable();
        let mut rig = started(config);
        rig.sim.fail_set_ups_at(Some(step));
        loses_its_supply(&mut rig, EL2008);
        for note in 1..10 {
            rig.steps(SET_UP_WITHIN);
            assert!(!in_control(&rig), "{step:?}");
            applied(&mut rig, "Note", Value::Number(note));
            let refused = rig.send("Lamp", ON);
            rig.step();
            assert_eq!(rig.outcome(refused), Some(Outcome::Rejected(MISSING)));
        }
        let tries = rig.sim.set_ups() - THE_STARTS;
        let seconds = (9 * SET_UP_WITHIN / 1000) as u64;
        assert!((9..=seconds).contains(&tries), "{step:?}: {tries} tries in {seconds} s");
        rig.sim.fail_set_ups_at(None);
        until_in_control(&mut rig);
        applied(&mut rig, "Lamp", ON);
    }
}

#[test]
fn a_device_that_goes_again_between_two_tries_is_waited_for() {
    let mut rig = started(clamp());
    rig.sim.fail_set_ups_at(Some(SetUpStep::SafeOp));
    loses_its_supply(&mut rig, EL2008);
    rig.step_until("a try", SET_UP_WITHIN, |rig| rig.sim.set_ups() > THE_STARTS);
    rig.sim.fail_set_ups_at(None);
    rig.sim.set_failing(true);
    let tries = rig.sim.set_ups();
    rig.steps(2 * SET_UP_WITHIN);
    assert_eq!(rig.sim.set_ups(), tries);
    rig.sim.set_failing(false);
    until_in_control(&mut rig);
}

#[test]
fn another_device_in_the_place_of_one_is_not_driven() {
    let mut config = clamp();
    let lamp = config.output("Lamp");
    config.on_cycle("LampIsOn", move |io| io.set(lamp, true));
    let mut rig = started(config);
    rig.sim.lose_supply(EL2008);
    rig.steps(LOST);
    rig.sim.replace_device(EL2008, Box::new(SimTerminal::new("EL4002")));
    for _ in 0..4 * SET_UP_WITHIN {
        rig.step();
        assert!(!in_control(&rig));
        let driven = |terminal: &mut SimTerminal| terminal.outputs().iter().any(|byte| *byte != 0);
        assert!(!rig.sim.with_device(EL2008, driven));
    }
    rig.sim.replace_device(EL2008, Box::new(SimTerminal::new("EL2008")));
    until_in_control(&mut rig);
}

// -- while it runs --

/// The terminal is back, and the mailbox thread has been asked for the set-up and not started it.
fn about_to_be_set_up(config: Config) -> Rig {
    let mut rig = started(config);
    loses_its_supply(&mut rig, EL2008);
    for _ in 0..SET_UP_WITHIN {
        rig.step();
        let exchanges = rig.sim.exchanges();
        rig.step_with_the_mailbox_busy();
        // The mailbox thread has the bus.
        if rig.sim.exchanges() == exchanges {
            return rig;
        }
    }
    panic!("no set-up was asked for");
}

#[test]
fn the_cycle_goes_on_while_the_ring_is_set_up() {
    let mut config = clamp();
    let _note = config.virtual_signal("Note", 0).client_writable();
    let counted = config.virtual_signal("Counted", 0).read_only();
    config.on_cycle("Counts", move |io| io.set(counted, io.read(counted) + 1).unwrap());
    let mut rig = about_to_be_set_up(config);
    let Value::Number(before) = rig.reading("Counted").value else { panic!("a number") };
    let long = 5 * SET_UP_WITHIN;
    let note = rig.send("Note", Value::Number(7));
    let refused = rig.send("Lamp", ON);
    for _ in 0..long {
        rig.step_with_the_mailbox_busy();
    }
    assert_eq!(rig.outcome(note), Some(Outcome::Applied));
    assert_eq!(rig.outcome(refused), Some(Outcome::Rejected(MISSING)));
    assert_eq!(rig.reading("Counted").value, Value::Number(before + long as i32));
    until_in_control(&mut rig);
}

/// Asks for the product code of the terminal the ring is set up again for.
fn read_of_its_product(rig: &Rig) -> Receiver<SdoReply> {
    rig.port.mailbox.sdo_read(EL2008, 0x1018, 2).unwrap()
}

#[test]
fn a_transfer_asked_for_while_the_ring_is_set_up_gets_an_error_and_one_after_it_is_carried_out() {
    let mut rig = about_to_be_set_up(clamp());
    let during = read_of_its_product(&rig);
    until_in_control(&mut rig);
    assert!(matches!(during.try_recv(), Ok(Err(MailboxError::Bus(_)))));
    let after = read_of_its_product(&rig);
    rig.step();
    assert!(matches!(after.try_recv(), Ok(Ok(_))));
}

#[test]
fn a_transfer_asked_for_between_two_tries_gets_an_error() {
    let mut rig = about_to_be_set_up(clamp());
    rig.sim.fail_set_ups_at(Some(SetUpStep::Op));
    rig.steps(2);
    let between = read_of_its_product(&rig);
    rig.step();
    assert!(matches!(between.try_recv(), Ok(Err(MailboxError::Bus(_)))));
}

// -- who is missing --

#[test]
fn a_device_that_does_not_answer_is_told_by_its_own_condition_until_the_ring_is_whole() {
    let mut rig = started(clamp());
    assert_eq!(missing(&rig), []);
    rig.sim.lose_supply(1);
    rig.steps(LOST);
    assert_eq!(missing(&rig), [1]);
    let condition = rig.reading(&format!("EL1008@1.{NOT_ANSWERING}"));
    assert_eq!(condition.value, ON);
    assert_eq!(condition.fresh_at, Some(rig.state.as_ref().unwrap().period));
    // Back without its address it does not answer by it.
    rig.sim.return_supply(1);
    rig.steps(LOST);
    assert_eq!(missing(&rig), [1]);
    until_in_control(&mut rig);
    assert_eq!(missing(&rig), []);
}

#[test]
fn every_device_behind_one_that_lost_its_supply_is_told_as_not_answering() {
    let mut rig = started(clamp());
    rig.sim.lose_supply(EL2008);
    rig.sim.cut_off_behind(EL2008, true);
    rig.steps(LOST);
    assert_eq!(missing(&rig), [EL2008, EL4002]);
    rig.sim.cut_off_behind(EL2008, false);
    rig.sim.return_supply(EL2008);
    until_in_control(&mut rig);
    assert_eq!(missing(&rig), []);
}

#[test]
fn on_a_silent_ring_no_device_is_told_as_the_missing_one() {
    let mut rig = started(clamp());
    rig.sim.set_failing(true);
    rig.steps(SET_UP_WITHIN);
    assert_eq!(missing(&rig), []);
}

// -- devices nothing declares --

#[test]
fn a_ring_with_a_device_nothing_declares_is_set_up_again_once_that_one_is_there_too() {
    let file = common::clamp_without_its_coupler()
        .replace("period_us = 1000", "period_us = 1000\nallow_undeclared_devices = true");
    let mut rig = Rig::start(common::devices(&file), clamp_ring(), &Default::default()).unwrap();
    rig.steps(2);
    rig.sim.lose_supply(0);
    loses_its_supply(&mut rig, EL2008);
    rig.steps(SET_UP_WITHIN);
    assert_eq!(rig.sim.set_ups(), THE_STARTS);
    rig.sim.return_supply(0);
    until_in_control(&mut rig);
}

#[test]
fn the_time_control_was_gone_runs_from_the_loss_over_the_set_up_to_its_return() {
    let mut rig = started(clamp());
    let period = rig.port.description.period;
    let before = rig.state.as_ref().unwrap().period;
    loses_its_supply(&mut rig, EL2008);
    until_in_control(&mut rig);
    let state = rig.state.as_ref().unwrap();
    let loss = state.control_loss.unwrap();
    assert!(loss.over && loss.count == 1);
    assert_eq!(loss.lasted, period * (state.period - before) as u32);
    assert!(loss.lasted > Duration::from_millis(LOST as u64));
}

/// The cycle thread ends the process on a panic, and a started server finds the ring whole.
#[test]
fn a_cycle_whose_mailbox_thread_is_gone_ends_once_the_ring_has_to_be_looked_at() {
    let mut rig = started(clamp());
    drop(rig.mailbox);
    let mut goes_on = || {
        let steps = || (0..5).for_each(|_| rig.cycle.step(WakeUp::ON_TIME));
        catch_unwind(AssertUnwindSafe(steps)).is_ok()
    };
    assert!(goes_on());
    rig.sim.lose_supply(EL2008);
    assert!(!goes_on());
}
